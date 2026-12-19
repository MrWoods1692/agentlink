use argon2::password_hash::PasswordHash;
use argon2::{Argon2, PasswordVerifier};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use chrono::{Duration, Utc};
use rand::Rng;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};

use crate::state::AppState;
use crate::util::{
    admin_contact_email, audit, banned_body, check_email_whitelist, client_ip, consume_captcha_token,
    email_verification_enabled, email_whitelist, get_setting_value, issue_captcha_token, new_id, now,
    now_plus_secs, random_token, sanitize_text, sha256_hex, validate_password, ApiError, ApiResult,
    SESSION_COOKIE,
};

pub struct AuthUser {
    pub user_id: String,
    pub role: String,
    pub email: String,
    pub nickname: String,
    pub avatar_url: String,
    pub csrf_token: String,
    pub session_id: String,
    pub user_type_id: i64,
    pub via_bearer: bool,
}

pub fn require_admin(user: &AuthUser) -> ApiResult<()> {
    if user.role == "admin" || user.role == "superadmin" {
        Ok(())
    } else {
        Err(ApiError::forbidden("ADMIN_REQUIRED", "需要管理员权限"))
    }
}

pub fn require_superadmin(user: &AuthUser) -> ApiResult<()> {
    if user.role == "superadmin" {
        Ok(())
    } else {
        Err(ApiError::forbidden("SUPERADMIN_REQUIRED", "仅超级管理员可执行此操作"))
    }
}

pub fn extract_token(headers: &HeaderMap) -> Option<(String, bool)> {
    if let Some(v) = headers.get(header::AUTHORIZATION) {
        if let Ok(s) = v.to_str() {
            if let Some(tok) = s.strip_prefix("Bearer ") {
                if !tok.trim().is_empty() {
                    return Some((tok.trim().to_string(), true));
                }
            }
        }
    }
    if let Some(v) = headers.get(header::COOKIE) {
        if let Ok(s) = v.to_str() {
            for part in s.split(';') {
                let part = part.trim();
                if let Some(val) = part.strip_prefix(&format!("{}=", SESSION_COOKIE)) {
                    if !val.is_empty() {
                        return Some((val.to_string(), false));
                    }
                }
            }
        }
    }
    None
}

async fn load_session_user(pool: &SqlitePool, token: &str) -> ApiResult<(AuthUser, Option<String>)> {
    let hash = sha256_hex(token);
    let row = sqlx::query(
        "SELECT s.id AS session_id, s.user_id, s.csrf_token, s.expires_at, s.revoked, u.role, u.primary_email, u.nickname,
                u.avatar_url, u.user_type_id, u.status, u.ban_reason, u.banned_until
         FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?",
    )
    .bind(&hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let Some(r) = row else {
        return Err(ApiError::unauthorized("UNAUTHORIZED", "登录状态已失效，请重新登录"));
    };
    let expires_at: String = r.get("expires_at");
    if expires_at < now() {
        let sid: String = r.get("session_id");
        let _ = sqlx::query("DELETE FROM sessions WHERE id = ?")
            .bind(&sid)
            .execute(pool)
            .await;
        return Err(ApiError::unauthorized("UNAUTHORIZED", "登录状态已过期，请重新登录"));
    }
    let user_id: String = r.get("user_id");
    let status: String = r.get("status");
    let banned_until: Option<String> = r.get("banned_until");
    if status == "banned" {
        if let Some(until) = &banned_until {
            if until.as_str() <= now().as_str() {
                let _ = sqlx::query("UPDATE users SET status='active', ban_reason=NULL, banned_until=NULL WHERE id=?")
                    .bind(&user_id)
                    .execute(pool)
                    .await;
            } else {
                return Err(banned_body(pool, r.get("ban_reason"), banned_until).await);
            }
        } else {
            return Err(banned_body(pool, r.get("ban_reason"), banned_until).await);
        }
    }
    let revoked: i64 = r.get("revoked");
    if revoked != 0 {
        return Err(ApiError::unauthorized("UNAUTHORIZED", "登录状态已失效，请重新登录"));
    }
    let user = AuthUser {
        user_id,
        role: r.get("role"),
        email: r.get("primary_email"),
        nickname: r.get("nickname"),
        avatar_url: r.get("avatar_url"),
        csrf_token: r.get("csrf_token"),
        session_id: r.get("session_id"),
        user_type_id: r.get("user_type_id"),
        via_bearer: false,
    };
    Ok((user, None))
}

impl axum::extract::FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let Some((token, via_bearer)) = extract_token(&parts.headers) else {
            return Err(ApiError::unauthorized("UNAUTHORIZED", "请先登录"));
        };
        let (mut user, _) = load_session_user(&state.pool, &token).await?;
        user.via_bearer = via_bearer;
        let method = parts.method.clone();
        if !via_bearer && matches!(method, Method::POST | Method::PUT | Method::PATCH | Method::DELETE) {
            let csrf = parts
                .headers
                .get("x-csrf-token")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            if csrf != user.csrf_token {
                return Err(ApiError::forbidden("CSRF_INVALID", "CSRF 校验失败，请刷新页面重试"));
            }
        }
        Ok(user)
    }
}

pub async fn create_session(
    pool: &SqlitePool,
    user_id: &str,
    ip: &str,
    ua: &str,
) -> Result<(String, String), sqlx::Error> {
    let token = random_token(32);
    let csrf = random_token(24);
    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_hash, csrf_token, expires_at, ip, user_agent, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(new_id("ses"))
    .bind(user_id)
    .bind(sha256_hex(&token))
    .bind(&csrf)
    .bind(now_plus_secs(30 * 86400))
    .bind(ip)
    .bind(ua)
    .bind(now())
    .execute(pool)
    .await?;
    Ok((token, csrf))
}

fn session_cookie(state: &AppState, token: &str) -> String {
    let mut c = format!(
        "{}={}; HttpOnly; SameSite=Lax; Path=/; Max-Age={}",
        SESSION_COOKIE,
        token,
        30 * 86400
    );
    if state.cookie_secure || state.public_url.starts_with("https://") {
        c.push_str("; Secure");
    }
    c
}

pub async fn user_public_json(pool: &SqlitePool, user_id: &str) -> ApiResult<Value> {
    let r = sqlx::query(
        "SELECT id, username, primary_email, nickname, bio, avatar_url, hide_on_leaderboard, role, user_type_id, status, created_at FROM users WHERE id = ?",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .ok_or_else(|| ApiError::not_found("用户不存在"))?;
    let type_row = sqlx::query("SELECT code, name, api_rpm, max_exec_timeout_sec, allow_relay, is_admin_unlimited FROM user_types WHERE id = ?")
        .bind(r.get::<i64, _>("user_type_id"))
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();
    let ut = match type_row {
        Some(t) => json!({
            "code": t.get::<String, _>("code"),
            "name": t.get::<String, _>("name"),
            "api_rpm": t.get::<i64, _>("api_rpm"),
            "max_exec_timeout_sec": t.get::<i64, _>("max_exec_timeout_sec"),
            "allow_relay": t.get::<i64, _>("allow_relay") != 0,
            "is_admin_unlimited": t.get::<i64, _>("is_admin_unlimited") != 0,
        }),
        None => Value::Null,
    };
    Ok(json!({
        "id": r.get::<String, _>("id"),
        "username": r.get::<Option<String>, _>("username"),
        "email": r.get::<String, _>("primary_email"),
        "nickname": r.get::<String, _>("nickname"),
        "bio": r.get::<String, _>("bio"),
        "avatar_url": r.get::<String, _>("avatar_url"),
        "hide_on_leaderboard": r.get::<i64, _>("hide_on_leaderboard") != 0,
        "role": r.get::<String, _>("role"),
        "status": r.get::<String, _>("status"),
        "user_type": ut,
        "created_at": r.get::<String, _>("created_at"),
    }))
}

pub async fn user_by_email(pool: &SqlitePool, email: &str) -> ApiResult<Option<sqlx::sqlite::SqliteRow>> {
    let email = email.trim().to_ascii_lowercase();
    let row = sqlx::query(
        "SELECT u.* FROM users u JOIN user_emails e ON e.user_id = u.id WHERE e.email = ? AND e.verified_at IS NOT NULL",
    )
    .bind(&email)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(row)
}

async fn user_by_username(pool: &SqlitePool, username: &str) -> ApiResult<Option<sqlx::sqlite::SqliteRow>> {
    let username = username.trim().to_ascii_lowercase();
    sqlx::query("SELECT * FROM users WHERE lower(username) = ?")
        .bind(&username)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))
}

pub async fn check_user_banned(pool: &SqlitePool, user_id: &str) -> ApiResult<()> {
    let row = sqlx::query("SELECT status, ban_reason, banned_until FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::unauthorized("UNAUTHORIZED", "用户不存在"))?;
    let status: String = row.get("status");
    if status == "banned" {
        let until: Option<String> = row.get("banned_until");
        if let Some(u) = &until {
            if u.as_str() <= now().as_str() {
                let _ = sqlx::query("UPDATE users SET status='active', ban_reason=NULL, banned_until=NULL WHERE id=?")
                    .bind(user_id)
                    .execute(pool)
                    .await;
                return Ok(());
            }
        }
        return Err(banned_body(pool, row.get("ban_reason"), until).await);
    }
    Ok(())
}

pub async fn session_cookie_response(
    state: &AppState,
    token: &str,
    status: StatusCode,
    body: Value,
) -> Response {
    let mut resp = (status, Json(body)).into_response();
    if let Ok(val) = HeaderValue::from_str(&session_cookie(state, token)) {
        resp.headers_mut().append(header::SET_COOKIE, val);
    }
    resp
}

// ---------------------------------------------------------------------------
// Captcha slider
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ChallengeBody {
    pub action: String,
}

pub async fn captcha_challenge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ChallengeBody>,
) -> ApiResult<Json<Value>> {
    let action = sanitize_text(&body.action, 32);
    if action.is_empty() {
        return Err(ApiError::bad_request("INVALID_ACTION", "缺少验证动作"));
    }
    let nonce = random_token(18);
    let ip = client_ip(&headers);
    let width = 320.0_f64;
    sqlx::query(
        "INSERT INTO captcha_challenges (nonce, action, width, ip, expires_at, used, created_at) VALUES (?, ?, ?, ?, ?, 0, ?)",
    )
    .bind(&nonce)
    .bind(&action)
    .bind(width)
    .bind(&ip)
    .bind(now_plus_secs(60))
    .bind(now())
    .execute(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({
        "nonce": nonce,
        "width": width,
        "expires_in": 60,
        "slider_text": "按住滑块，拖动到最右侧"
    })))
}

#[derive(Deserialize)]
pub struct Sample {
    pub t: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Deserialize)]
pub struct VerifyBody {
    pub nonce: String,
    pub action: String,
    pub samples: Vec<Sample>,
    #[serde(default)]
    pub duration_ms: f64,
}

pub async fn captcha_verify(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<VerifyBody>,
) -> ApiResult<Json<Value>> {
    let ip = client_ip(&headers);
    let row = sqlx::query("SELECT action, width, expires_at, used FROM captcha_challenges WHERE nonce = ?")
        .bind(&body.nonce)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::bad_request("CAPTCHA_INVALID", "验证挑战不存在或已失效"))?;
    let action: String = row.get("action");
    let width: f64 = row.get("width");
    let expires_at: String = row.get("expires_at");
    let used: i64 = row.get("used");
    if used != 0 || expires_at < now() || action != body.action {
        return Err(ApiError::bad_request("CAPTCHA_EXPIRED", "验证已过期，请重新拖动滑块"));
    }
    let s = &body.samples;
    let duration = if body.duration_ms > 0.0 {
        body.duration_ms
    } else if s.len() >= 2 {
        s[s.len() - 1].t - s[0].t
    } else {
        0.0
    };
    if s.len() < 6 {
        return Err(ApiError::bad_request("CAPTCHA_FAILED", "滑动轨迹样本不足"));
    }
    if duration < 180.0 {
        return Err(ApiError::bad_request("CAPTCHA_FAILED", "滑动速度异常（疑似脚本），请人工拖动"));
    }
    if duration > 60000.0 {
        return Err(ApiError::bad_request("CAPTCHA_EXPIRED", "滑动超时，请重试"));
    }
    let end_x = s.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
    if end_x < width * 0.95 {
        return Err(ApiError::bad_request("CAPTCHA_FAILED", "请将滑块拖动到最右侧"));
    }
    let min_y = s.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
    let max_y = s.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
    if max_y - min_y < 1.5 {
        return Err(ApiError::bad_request("CAPTCHA_FAILED", "轨迹过于机械（无纵向抖动）"));
    }
    // time monotonic, x mostly monotonic
    for w in s.windows(2) {
        if w[1].t < w[0].t - 0.001 {
            return Err(ApiError::bad_request("CAPTCHA_FAILED", "轨迹时间异常"));
        }
        if w[1].x < w[0].x - 6.0 {
            return Err(ApiError::bad_request("CAPTCHA_FAILED", "轨迹异常回退"));
        }
    }
    // speed variation (human-like acceleration)
    let mut speeds: Vec<f64> = Vec::new();
    for i in 1..s.len() {
        let dt = (s[i].t - s[i - 1].t) / 1000.0;
        if dt > 0.0 {
            speeds.push((s[i].x - s[i - 1].x).abs() / dt);
        }
    }
    let min_s = speeds.iter().cloned().fold(f64::INFINITY, f64::min);
    let max_s = speeds.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    if speeds.len() >= 4 && max_s < min_s * 1.25 && max_s < 900.0 {
        return Err(ApiError::bad_request("CAPTCHA_FAILED", "滑动缺乏自然加减速"));
    }

    sqlx::query("UPDATE captcha_challenges SET used = 1 WHERE nonce = ?")
        .bind(&body.nonce)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let token = issue_captcha_token(&state.pool, &action, &ip)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({"captcha_token": token, "expires_in": 300})))
}

// ---------------------------------------------------------------------------
// Register / Login / Logout / Me
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct RegisterBody {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub captcha_token: String,
}

async fn captcha_enabled(pool: &SqlitePool) -> bool {
    matches!(get_setting_value(pool, "captcha_enabled").await, Some(Value::Bool(true)))
}

async fn check_daily_registration_limit(pool: &SqlitePool) -> ApiResult<()> {
    let limit = get_setting_value(pool, "register_daily_limit")
        .await
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    if limit == 0 {
        return Ok(());
    }
    let today = Utc::now().date_naive().to_string();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE substr(created_at, 1, 10) = ?")
        .bind(today)
        .fetch_one(pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if count >= limit as i64 {
        return Err(ApiError::too_many("DAILY_REGISTRATION_LIMIT", "今日注册人数已达上限，请明天再试"));
    }
    Ok(())
}

pub async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RegisterBody>,
) -> ApiResult<Response> {
    let ip = client_ip(&headers);
    if !matches!(get_setting_value(&state.pool, "register_enabled").await, Some(Value::Bool(true))) {
        return Err(ApiError::forbidden("REGISTER_DISABLED", "当前站点已关闭注册"));
    }
    check_daily_registration_limit(&state.pool).await?;
    if captcha_enabled(&state.pool).await {
        consume_captcha_token(&state.pool, &body.captcha_token, "register", &ip).await?;
    }
    let email = body.email.trim().to_ascii_lowercase();
    let whitelist = email_whitelist(&state.pool).await;
    check_email_whitelist(&email, &whitelist).map_err(|m| ApiError::bad_request("EMAIL_NOT_ALLOWED", m))?;
    validate_password(&body.password, &email).map_err(|m| ApiError::bad_request("WEAK_PASSWORD", m))?;
    let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM user_emails WHERE email = ?")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if exists.is_some() {
        return Err(ApiError::conflict("EMAIL_TAKEN", "该邮箱已注册，请直接登录或重置密码"));
    }
    let nickname_raw = if body.nickname.trim().is_empty() {
        email.split('@').next().unwrap_or("user").to_string()
    } else {
        body.nickname.trim().to_string()
    };
    let nickname = sanitize_text(&nickname_raw, 24);
    if nickname.chars().count() < 2 {
        return Err(ApiError::bad_request("INVALID_NICKNAME", "昵称长度需为 2–24 个字符"));
    }
    let default_type: i64 = sqlx::query_scalar("SELECT id FROM user_types WHERE code = 'free'")
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .unwrap_or(1);
    let user_id = new_id("usr");
    let ts = now();
    let password_hash = crate::db::hash_password(&body.password);
    let mut tx = state.pool.begin().await.map_err(|e| ApiError::internal(e.to_string()))?;
    // Serialise new-account transactions so concurrent registrations cannot exceed the quota.
    // A write acquires SQLite's reserved lock before the quota is re-checked.
    sqlx::query("UPDATE site_settings SET updated_at = updated_at WHERE key = 'register_daily_limit'")
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    check_daily_registration_limit(&state.pool).await?;
    sqlx::query(
        "INSERT INTO users (id, primary_email, password_hash, nickname, bio, role, user_type_id, status, created_at)
         VALUES (?, ?, ?, ?, '', 'user', ?, 'active', ?)",
    )
    .bind(&user_id)
    .bind(&email)
    .bind(&password_hash)
    .bind(&nickname)
    .bind(default_type)
    .bind(&ts)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    sqlx::query(
        "INSERT INTO user_emails (id, user_id, email, is_primary, verified_at, created_at) VALUES (?, ?, ?, 1, ?, ?)",
    )
    .bind(new_id("em"))
    .bind(&user_id)
    .bind(&email)
    .bind(&ts)
    .bind(&ts)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    tx.commit().await.map_err(|e| ApiError::internal(e.to_string()))?;

    let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
    let (token, csrf) = create_session(&state.pool, &user_id, &ip, ua)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user_id), "user.register", Some("user"), Some(&user_id), &ip, json!({"email": email})).await;
    let user = user_public_json(&state.pool, &user_id).await?;
    Ok(session_cookie_response(&state, &token, StatusCode::CREATED, json!({"user": user, "csrf_token": csrf})).await)
}

#[derive(Deserialize)]
pub struct LoginBody {
    pub email: String,
    pub password: String,
    #[serde(default)]
    pub captcha_token: String,
}

pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<LoginBody>,
) -> ApiResult<Response> {
    let ip = client_ip(&headers);
    let email = body.email.trim().to_ascii_lowercase();
    let fail_key = format!("{}|{}", email, ip);
    let (failed_count, need_captcha) = {
        let map = state.hub.login_failures.lock().await;
        match map.get(&fail_key) {
            Some((c, ts)) if Utc::now().timestamp() - *ts < 1800 => (*c, *c >= 3),
            _ => (0, false),
        }
    };
    let captcha_on = captcha_enabled(&state.pool).await;
    if captcha_on && (need_captcha || !body.captcha_token.trim().is_empty()) {
        if body.captcha_token.trim().is_empty() {
            return Err(ApiError::new(
                StatusCode::PRECONDITION_REQUIRED,
                "CAPTCHA_REQUIRED",
                "连续登录失败，请完成滑块人机验证后重试",
            ));
        }
        consume_captcha_token(&state.pool, &body.captcha_token, "login", &ip).await?;
    }
    let _ = failed_count;

    let user_row = if email.contains('@') {
        user_by_email(&state.pool, &email).await?
    } else {
        user_by_username(&state.pool, &email).await?
    };
    let Some(u) = user_row else {
        record_login_failure(&state, &fail_key).await;
        audit(&state.pool, None, "auth.login_failed", Some("email"), Some(&email), &ip, json!({"reason": "not_found"})).await;
        return Err(ApiError::unauthorized("INVALID_CREDENTIALS", "邮箱/用户名或密码错误"));
    };
    let hash: String = u.get("password_hash");
    let ok = PasswordHash::new(&hash)
        .ok()
        .map(|parsed| Argon2::default().verify_password(body.password.as_bytes(), &parsed).is_ok())
        .unwrap_or(false);
    if !ok {
        record_login_failure(&state, &fail_key).await;
        audit(&state.pool, Some(u.get::<String, _>("id").as_str()), "auth.login_failed", Some("email"), Some(&email), &ip, json!({"reason": "bad_password"})).await;
        return Err(ApiError::unauthorized("INVALID_CREDENTIALS", "邮箱/用户名或密码错误"));
    }
    state.hub.login_failures.lock().await.remove(&fail_key);
    let user_id: String = u.get("id");
    check_user_banned(&state.pool, &user_id).await?;
    let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
    let (token, csrf) = create_session(&state.pool, &user_id, &ip, ua)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let user = user_public_json(&state.pool, &user_id).await?;
    Ok(session_cookie_response(&state, &token, StatusCode::OK, json!({"user": user, "csrf_token": csrf})).await)
}

async fn record_login_failure(state: &AppState, fail_key: &str) {
    let mut map = state.hub.login_failures.lock().await;
    let now_ts = Utc::now().timestamp();
    match map.get_mut(fail_key) {
        Some((c, ts)) if now_ts - *ts < 1800 => {
            *c += 1;
            *ts = now_ts;
        }
        _ => {
            map.insert(fail_key.to_string(), (1, now_ts));
        }
    }
    if map.len() > 20000 {
        map.retain(|_, (_, ts)| now_ts - *ts < 1800);
    }
}

pub async fn logout(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Response> {
    sqlx::query("DELETE FROM sessions WHERE id = ?")
        .bind(&user.session_id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let mut resp = Json(json!({"ok": true})).into_response();
    resp.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_str(&format!("{}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0", SESSION_COOKIE)).unwrap(),
    );
    Ok(resp)
}

pub async fn me(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let user_json = user_public_json(&state.pool, &user.user_id).await?;
    let unread: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM announcements a
         WHERE a.status = 'published' AND a.level IN ('important','urgent')
           AND (a.publish_at IS NULL OR a.publish_at <= ?) AND (a.expire_at IS NULL OR a.expire_at > ?)
           AND NOT EXISTS (SELECT 1 FROM announcement_reads r WHERE r.announcement_id = a.id AND r.user_id = ?)",
    )
    .bind(now())
    .bind(now())
    .bind(&user.user_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);
    Ok(Json(json!({
        "user": user_json,
        "csrf_token": user.csrf_token,
        "unread_important_announcements": unread,
        "admin_contact_email": admin_contact_email(&state.pool).await,
    })))
}

// ---------------------------------------------------------------------------
// Password reset
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ResetSendBody {
    pub email: String,
    #[serde(default)]
    pub captcha_token: String,
}

pub async fn reset_send(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ResetSendBody>,
) -> ApiResult<Json<Value>> {
    let ip = client_ip(&headers);
    if captcha_enabled(&state.pool).await {
        consume_captcha_token(&state.pool, &body.captcha_token, "reset_pwd", &ip).await?;
    }
    let email = body.email.trim().to_ascii_lowercase();
    let exists = user_by_email(&state.pool, &email).await?;
    if exists.is_none() {
        return Err(ApiError::not_found("该邮箱未注册"));
    }
    // cooldown 60s per email or IP
    let recent: Option<(String,)> = sqlx::query_as(
        "SELECT created_at FROM verification_codes WHERE purpose = 'reset_pwd' AND (email = ? OR ip = ?) ORDER BY created_at DESC LIMIT 1",
    )
    .bind(&email)
    .bind(&ip)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    if let Some((created,)) = recent {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&created) {
            if (Utc::now() - dt.with_timezone(&Utc)).num_seconds() < 60 {
                return Err(ApiError::too_many("CODE_COOLDOWN", "发送过于频繁，请 60 秒后再试"));
            }
        }
    }
    let code: String = format!("{:06}", rand::thread_rng().gen_range(0..1_000_000u32));
    let code_hash = sha256_hex(&format!("reset_pwd:{}:{}", email, code));
    sqlx::query(
        "INSERT INTO verification_codes (id, email, purpose, code_hash, expires_at, attempts, used_at, ip, created_at)
         VALUES (?, ?, 'reset_pwd', ?, ?, 0, NULL, ?, ?)",
    )
    .bind(new_id("vc"))
    .bind(&email)
    .bind(&code_hash)
    .bind(now_plus_secs(600))
    .bind(&ip)
    .bind(now())
    .execute(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let sent = crate::mailer::send_code(&state, &email, &code, "重置密码").await;
    audit(&state.pool, None, "auth.reset_code_requested", Some("email"), Some(&email), &ip, json!({"sent": sent})).await;
    let mut resp = json!({
        "ok": true,
        "message": if sent { "验证码已发送至邮箱，10 分钟内有效" } else { "验证码已生成（当前未配置 SMTP，开发模式直接返回）" },
        "expires_in": 600,
        "smtp_sent": sent
    });
    if !sent {
        resp["dev_code"] = json!(code);
    }
    Ok(Json(resp))
}

#[derive(Deserialize)]
pub struct ResetConfirmBody {
    pub email: String,
    pub code: String,
    pub new_password: String,
}

pub async fn reset_confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ResetConfirmBody>,
) -> ApiResult<Json<Value>> {
    let ip = client_ip(&headers);
    let email = body.email.trim().to_ascii_lowercase();

    // 邮箱验证码校验：仅当全局开关开启时要求。关闭则跳过，直接校验账号与密码强度。
    let mut used_code_id: Option<String> = None;
    if email_verification_enabled(&state.pool).await {
        let row = sqlx::query(
            "SELECT id, code_hash, expires_at, attempts, used_at FROM verification_codes
             WHERE email = ? AND purpose = 'reset_pwd' ORDER BY created_at DESC LIMIT 1",
        )
        .bind(&email)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::bad_request("CODE_INVALID", "验证码不存在或已过期"))?;
        let id: String = row.get("id");
        let stored_hash: String = row.get("code_hash");
        let expires_at: String = row.get("expires_at");
        let attempts: i64 = row.get("attempts");
        let used_at: Option<String> = row.get("used_at");
        if used_at.is_some() || expires_at < now() || attempts >= 5 {
            return Err(ApiError::bad_request("CODE_EXPIRED", "验证码已失效，请重新获取"));
        }
        let candidate = sha256_hex(&format!("reset_pwd:{}:{}", email, body.code.trim()));
        if candidate != stored_hash {
            sqlx::query("UPDATE verification_codes SET attempts = attempts + 1 WHERE id = ?")
                .bind(&id)
                .execute(&state.pool)
                .await
                .ok();
            return Err(ApiError::bad_request("CODE_INVALID", "验证码错误"));
        }
        used_code_id = Some(id);
    }

    validate_password(&body.new_password, &email).map_err(|m| ApiError::bad_request("WEAK_PASSWORD", m))?;
    let user_row = user_by_email(&state.pool, &email).await?;
    let Some(u) = user_row else {
        return Err(ApiError::not_found("账号不存在"));
    };
    let user_id: String = u.get("id");
    let new_hash = crate::db::hash_password(&body.new_password);
    let mut tx = state.pool.begin().await.map_err(|e| ApiError::internal(e.to_string()))?;
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(&new_hash)
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let code_verified = used_code_id.is_some();
    if let Some(id) = used_code_id {
        sqlx::query("UPDATE verification_codes SET used_at = ? WHERE id = ?")
            .bind(now())
            .bind(&id)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
    }
    sqlx::query("DELETE FROM sessions WHERE user_id = ?")
        .bind(&user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    tx.commit().await.map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user_id), "auth.password_reset", Some("user"), Some(&user_id), &ip, json!({"code_verified": code_verified})).await;
    Ok(Json(json!({"ok": true, "message": "密码已重置，所有旧的登录会话已失效，请重新登录"})))
}

// ---------------------------------------------------------------------------
// OAuth (GitHub / LinuxDo)
// ---------------------------------------------------------------------------

async fn oauth_config(state: &AppState, provider: &str) -> Option<Value> {
    let key = format!("oauth_{}", provider);
    let mut v = get_setting_value(&state.pool, &key).await?;
    if let Some(obj) = v.as_object_mut() {
        if let Some(sec) = obj.get("client_secret").and_then(|x| x.as_str()) {
            obj.insert("client_secret".into(), json!(crate::util::decrypt_secret(sec)));
        }
    }
    Some(v)
}

pub async fn oauth_start(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Result<Response, ApiError> {
    if provider != "github" && provider != "linuxdo" {
        return Err(ApiError::not_found("不支持的第三方登录"));
    }
    let cfg = oauth_config(&state, &provider).await.unwrap_or(Value::Null);
    if cfg.get("enabled").and_then(|v| v.as_bool()) != Some(true) {
        return Err(ApiError::bad_request("OAUTH_DISABLED", "该第三方登录方式未启用"));
    }
    let client_id = cfg.get("client_id").and_then(|v| v.as_str()).unwrap_or("");
    if client_id.is_empty() {
        return Err(ApiError::bad_request("OAUTH_NOT_CONFIGURED", "第三方登录参数未配置"));
    }
    let mut bind_user_id: Option<String> = None;
    if q.get("bind").map(|s| s == "1").unwrap_or(false) {
        if let Some((token, _)) = extract_token(&headers) {
            if let Ok((u, _)) = load_session_user(&state.pool, &token).await {
                bind_user_id = Some(u.user_id);
            }
        }
        if bind_user_id.is_none() {
            return Err(ApiError::unauthorized("UNAUTHORIZED", "请先登录后再绑定第三方账号"));
        }
    }
    let auth_state = crate::util::encode_state();
    sqlx::query("INSERT INTO oauth_states (state, provider, user_id, expires_at, created_at) VALUES (?, ?, ?, ?, ?)")
        .bind(&auth_state)
        .bind(&provider)
        .bind(&bind_user_id)
        .bind(now_plus_secs(600))
        .bind(now())
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let redirect_uri = cfg
        .get("redirect_uri")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{}/api/v1/auth/oauth/{}/callback", state.public_url.trim_end_matches('/'), provider));
    let authorize_url = cfg.get("authorize_url").and_then(|v| v.as_str()).unwrap_or("");
    let scope = cfg.get("scope").and_then(|v| v.as_str()).unwrap_or("read:user");
    let url = format!(
        "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}",
        authorize_url,
        urlencoding::encode(client_id),
        urlencoding::encode(&redirect_uri),
        urlencoding::encode(scope),
        urlencoding::encode(&auth_state),
    );
    Ok(Redirect::temporary(&url).into_response())
}

pub async fn oauth_callback(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    Query(q): Query<std::collections::HashMap<String, String>>,
) -> Response {
    match oauth_callback_inner(&state, &provider, &headers, &q).await {
        Ok(resp) => resp,
        Err(e) => {
            let reason = urlencoding::encode(&e.code);
            Redirect::temporary(&format!("/#/login?oauth_error={}", reason)).into_response()
        }
    }
}

async fn oauth_callback_inner(
    state: &AppState,
    provider: &str,
    headers: &HeaderMap,
    q: &std::collections::HashMap<String, String>,
) -> ApiResult<Response> {
    let ip = client_ip(headers);
    if provider != "github" && provider != "linuxdo" {
        return Err(ApiError::not_found("不支持的第三方登录"));
    }
    if let Some(err) = q.get("error") {
        return Err(ApiError::bad_request("OAUTH_DENIED", format!("第三方授权被拒绝: {}", err)));
    }
    let code = q.get("code").cloned().unwrap_or_default();
    let st = q.get("state").cloned().unwrap_or_default();
    if code.is_empty() || st.is_empty() {
        return Err(ApiError::bad_request("OAUTH_INVALID", "回调参数缺失"));
    }
    let state_row = sqlx::query("SELECT provider, user_id, expires_at FROM oauth_states WHERE state = ?")
        .bind(&st)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::bad_request("OAUTH_STATE_INVALID", "授权状态已失效，请重试"))?;
    let _ = sqlx::query("DELETE FROM oauth_states WHERE state = ?").bind(&st).execute(&state.pool).await;
    let expires_at: String = state_row.get("expires_at");
    let stored_provider: String = state_row.get("provider");
    let bind_user_id: Option<String> = state_row.get("user_id");
    if expires_at < now() || stored_provider != provider {
        return Err(ApiError::bad_request("OAUTH_STATE_INVALID", "授权状态已过期，请重试"));
    }
    let cfg = oauth_config(state, provider)
        .await
        .ok_or_else(|| ApiError::bad_request("OAUTH_NOT_CONFIGURED", "第三方登录参数未配置"))?;
    if cfg.get("enabled").and_then(|v| v.as_bool()) != Some(true) {
        return Err(ApiError::bad_request("OAUTH_DISABLED", "该第三方登录方式未启用"));
    }
    let client_id = cfg.get("client_id").and_then(|v| v.as_str()).unwrap_or("");
    let client_secret = cfg.get("client_secret").and_then(|v| v.as_str()).unwrap_or("");
    let redirect_uri = cfg
        .get("redirect_uri")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("{}/api/v1/auth/oauth/{}/callback", state.public_url.trim_end_matches('/'), provider));
    let token_url = cfg.get("token_url").and_then(|v| v.as_str()).unwrap_or("");
    let token_resp = state
        .http
        .post(token_url)
        .header("Accept", "application/json")
        .form(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("code", code.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("grant_type", "authorization_code"),
        ])
        .send()
        .await
        .map_err(|e| ApiError::bad_request("OAUTH_TOKEN_FAILED", format!("换取访问令牌失败: {}", e)))?;
    let token_text = token_resp.text().await.unwrap_or_default();
    let access_token = serde_json::from_str::<Value>(&token_text)
        .ok()
        .and_then(|v| v.get("access_token").and_then(|t| t.as_str()).map(|s| s.to_string()))
        .or_else(|| {
            token_text.split('&').find_map(|pair| {
                let (k, v) = pair.split_once('=')?;
                if k == "access_token" {
                    urlencoding::decode(v).ok().map(|s| s.to_string())
                } else {
                    None
                }
            })
        })
        .unwrap_or_default();
    if access_token.is_empty() {
        return Err(ApiError::bad_request("OAUTH_TOKEN_FAILED", "第三方未返回有效访问令牌"));
    }
    let userinfo_url = cfg.get("userinfo_url").and_then(|v| v.as_str()).unwrap_or("");
    let info_resp = state
        .http
        .get(userinfo_url)
        .bearer_auth(&access_token)
        .header("Accept", "application/json")
        .header("User-Agent", "AgentLink/1.0")
        .send()
        .await
        .map_err(|e| ApiError::bad_request("OAUTH_USERINFO_FAILED", format!("获取用户信息失败: {}", e)))?;
    let info: Value = info_resp
        .json()
        .await
        .map_err(|e| ApiError::bad_request("OAUTH_USERINFO_FAILED", format!("解析用户信息失败: {}", e)))?;
    let provider_user_id = info
        .get("id")
        .or_else(|| info.get("sub"))
        .map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    if provider_user_id.is_empty() {
        return Err(ApiError::bad_request("OAUTH_USERINFO_FAILED", "第三方用户标识缺失"));
    }
    let username = info
        .get("login")
        .or_else(|| info.get("username"))
        .or_else(|| info.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("user")
        .to_string();
    let avatar = info
        .get("avatar_url")
        .or_else(|| info.get("avatar_template"))
        .or_else(|| info.get("avatar"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let provider_email = info
        .get("email")
        .and_then(|v| v.as_str())
        .filter(|s| s.contains('@'))
        .map(|s| s.to_ascii_lowercase());

    // Bind to already logged-in account
    if let Some(uid) = bind_user_id {
        let existing: Option<(String,)> = sqlx::query_as(
            "SELECT user_id FROM user_oauth_accounts WHERE provider = ? AND provider_user_id = ?",
        )
        .bind(provider)
        .bind(&provider_user_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
        if let Some((owner,)) = existing {
            if owner != uid {
                return Err(ApiError::conflict("OAUTH_ALREADY_BOUND", "该第三方账号已绑定至其他平台账号"));
            }
        } else {
            sqlx::query(
                "INSERT INTO user_oauth_accounts (id, user_id, provider, provider_user_id, provider_username, provider_avatar, bound_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(new_id("oa"))
            .bind(&uid)
            .bind(provider)
            .bind(&provider_user_id)
            .bind(&username)
            .bind(&avatar)
            .bind(now())
            .execute(&state.pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
            audit(&state.pool, Some(&uid), "oauth.bind", Some("user"), Some(&uid), &ip, json!({"provider": provider, "username": username})).await;
        }
        let mut resp = Redirect::temporary("/#/console/security?oauth=bound").into_response();
        if let Some((token, _)) = extract_token(headers) {
            if let Ok(val) = HeaderValue::from_str(&session_cookie(state, &token)) {
                resp.headers_mut().append(header::SET_COOKIE, val);
            }
        }
        return Ok(resp);
    }

    // Login / auto-provision
    let linked = sqlx::query("SELECT user_id FROM user_oauth_accounts WHERE provider = ? AND provider_user_id = ?")
        .bind(provider)
        .bind(&provider_user_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let user_id = if let Some(r) = linked {
        r.get::<String, _>("user_id")
    } else {
        // Try existing email first
        let existing_user = if let Some(email) = &provider_email {
            user_by_email(&state.pool, email).await?
        } else {
            None
        };
        let uid = if let Some(u) = existing_user {
            let id: String = u.get("id");
            id
        } else {
            if !matches!(get_setting_value(&state.pool, "register_enabled").await, Some(Value::Bool(true))) {
                return Err(ApiError::forbidden("REGISTER_DISABLED", "当前站点已关闭注册"));
            }
            check_daily_registration_limit(&state.pool).await?;
            let email = provider_email.clone().unwrap_or_else(|| {
                format!("{}_{}@oauth.agentlink.local", provider, provider_user_id)
            });
            // generate unique local email if collisions
            let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM user_emails WHERE email = ?")
                .bind(&email)
                .fetch_optional(&state.pool)
                .await
                .map_err(|e| ApiError::internal(e.to_string()))?;
            let email = if exists.is_some() {
                format!("{}_{}@oauth.agentlink.local", provider, provider_user_id)
            } else {
                email
            };
            let default_type: i64 = sqlx::query_scalar("SELECT id FROM user_types WHERE code = 'free'")
                .fetch_optional(&state.pool)
                .await
                .ok()
                .flatten()
                .unwrap_or(1);
            let id = new_id("usr");
            let nick_base = sanitize_text(&username, 24);
            let nickname = if nick_base.chars().count() >= 2 {
                nick_base
            } else {
                format!("{}用户", provider)
            };
            let ts = now();
            let mut tx = state.pool.begin().await.map_err(|e| ApiError::internal(e.to_string()))?;
            sqlx::query("UPDATE site_settings SET updated_at = updated_at WHERE key = 'register_daily_limit'")
                .execute(&mut *tx)
                .await
                .map_err(|e| ApiError::internal(e.to_string()))?;
            check_daily_registration_limit(&state.pool).await?;
            sqlx::query(
                "INSERT INTO users (id, primary_email, password_hash, nickname, bio, avatar_url, role, user_type_id, status, created_at)
                 VALUES (?, ?, ?, ?, '', ?, 'user', ?, 'active', ?)",
            )
            .bind(&id)
            .bind(&email)
            .bind(crate::db::hash_password(&crate::util::random_token(24)))
            .bind(&nickname)
            .bind(&avatar)
            .bind(default_type)
            .bind(&ts)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
            sqlx::query(
                "INSERT INTO user_emails (id, user_id, email, is_primary, verified_at, created_at) VALUES (?, ?, ?, 1, ?, ?)",
            )
            .bind(new_id("em"))
            .bind(&id)
            .bind(&email)
            .bind(&ts)
            .bind(&ts)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
            tx.commit().await.map_err(|e| ApiError::internal(e.to_string()))?;
            audit(&state.pool, Some(&id), "user.register_oauth", Some("user"), Some(&id), &ip, json!({"provider": provider})).await;
            id
        };
        sqlx::query(
            "INSERT INTO user_oauth_accounts (id, user_id, provider, provider_user_id, provider_username, provider_avatar, bound_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(new_id("oa"))
        .bind(&uid)
        .bind(provider)
        .bind(&provider_user_id)
        .bind(&username)
        .bind(&avatar)
        .bind(now())
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
        uid
    };
    check_user_banned(&state.pool, &user_id).await?;
    let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("");
    let (token, _) = create_session(&state.pool, &user_id, &ip, ua)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let mut resp = Redirect::temporary("/#/console").into_response();
    if let Ok(val) = HeaderValue::from_str(&session_cookie(state, &token)) {
        resp.headers_mut().append(header::SET_COOKIE, val);
    }
    Ok(resp)
}

pub fn auth_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/captcha/slider/challenge", post(captcha_challenge))
        .route("/api/v1/captcha/slider/verify", post(captcha_verify))
        .route("/api/v1/auth/register", post(register))
        .route("/api/v1/auth/login", post(login))
        .route("/api/v1/auth/logout", post(logout))
        .route("/api/v1/auth/me", get(me))
        .route("/api/v1/auth/reset/send", post(reset_send))
        .route("/api/v1/auth/reset/confirm", post(reset_confirm))
        .route("/api/v1/auth/oauth/{provider}/start", get(oauth_start))
        .route("/api/v1/auth/oauth/{provider}/callback", get(oauth_callback))
}
