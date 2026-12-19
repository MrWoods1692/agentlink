use argon2::password_hash::PasswordHash;
use argon2::{Argon2, PasswordVerifier};
use axum::extract::{Multipart, Path, State};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use rand::Rng;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use std::io::Cursor;

use crate::auth::{check_user_banned, AuthUser};
use crate::state::AppState;
use crate::util::{
    audit, check_email_whitelist, client_ip, consume_captcha_token, email_verification_enabled,
    email_whitelist, get_setting_value, new_id, now, now_plus_secs, sanitize_text, sha256_hex,
    validate_password, ApiError, ApiResult,
};

pub fn account_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/account/emails", get(list_emails))
        .route("/api/v1/account/emails/request", post(request_bind_email))
        .route("/api/v1/account/emails/verify", post(verify_bind_email))
        .route("/api/v1/account/emails/{id}/primary", post(set_primary_email))
        .route("/api/v1/account/emails/{id}/remove", post(remove_email))
        .route("/api/v1/account/profile", put(update_profile))
        .route("/api/v1/account/password", put(change_password))
        .route("/api/v1/account/avatar", post(upload_avatar))
        .route("/api/v1/account/oauth", get(list_oauth))
        .route("/api/v1/account/oauth/{provider}", delete(unbind_oauth))
        .route("/api/v1/account/sessions", get(list_sessions))
}

async fn verify_user_password(state: &AppState, user_id: &str, password: &str) -> ApiResult<bool> {
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .unwrap_or_default();
    Ok(PasswordHash::new(&hash)
        .ok()
        .map(|p| Argon2::default().verify_password(password.as_bytes(), &p).is_ok())
        .unwrap_or(false))
}

async fn list_emails(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let emails = sqlx::query(
        "SELECT id, email, is_primary, verified_at, created_at FROM user_emails WHERE user_id = ? ORDER BY is_primary DESC, created_at ASC",
    )
    .bind(&user.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = emails
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String, _>("id"),
                "email": r.get::<String, _>("email"),
                "is_primary": r.get::<i64, _>("is_primary") != 0,
                "verified": r.get::<Option<String>, _>("verified_at").is_some(),
                "created_at": r.get::<String, _>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!({"emails": items, "primary_email": user.email})))
}

#[derive(Deserialize)]
pub struct BindEmailRequestBody {
    pub email: String,
    #[serde(default)]
    pub captcha_token: String,
}

async fn request_bind_email(
    State(state): State<AppState>,
    user: AuthUser,
    headers: axum::http::HeaderMap,
    Json(body): Json<BindEmailRequestBody>,
) -> ApiResult<Json<Value>> {
    check_user_banned(&state.pool, &user.user_id).await?;
    let ip = client_ip(&headers);
    if matches!(get_setting_value(&state.pool, "captcha_enabled").await, Some(Value::Bool(true))) {
        consume_captcha_token(&state.pool, &body.captcha_token, "bind_email", &ip).await?;
    }
    let email = body.email.trim().to_ascii_lowercase();
    let whitelist = email_whitelist(&state.pool).await;
    check_email_whitelist(&email, &whitelist).map_err(|m| ApiError::bad_request("EMAIL_NOT_ALLOWED", m))?;
    let taken: Option<(String,)> = sqlx::query_as("SELECT id FROM user_emails WHERE email = ?")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if taken.is_some() {
        return Err(ApiError::conflict("EMAIL_TAKEN", "该邮箱已被使用"));
    }
    let recent: Option<(String,)> = sqlx::query_as(
        "SELECT created_at FROM verification_codes WHERE purpose = 'bind_email' AND email = ? ORDER BY created_at DESC LIMIT 1",
    )
    .bind(&email)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    if let Some((created,)) = recent {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&created) {
            if (chrono::Utc::now() - dt.with_timezone(&chrono::Utc)).num_seconds() < 60 {
                return Err(ApiError::too_many("CODE_COOLDOWN", "发送过于频繁，请 60 秒后再试"));
            }
        }
    }
    let code: String = format!("{:06}", rand::thread_rng().gen_range(0..1_000_000u32));
    let code_hash = sha256_hex(&format!("bind_email:{}:{}", email, code));
    sqlx::query(
        "INSERT INTO verification_codes (id, email, purpose, code_hash, expires_at, attempts, used_at, ip, created_at)
         VALUES (?, ?, 'bind_email', ?, ?, 0, NULL, 'local', ?)",
    )
    .bind(new_id("vc"))
    .bind(&email)
    .bind(&code_hash)
    .bind(now_plus_secs(600))
    .bind(now())
    .execute(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let sent = crate::mailer::send_code(&state, &email, &code, "绑定邮箱").await;
    let mut resp = json!({"ok": true, "smtp_sent": sent, "message": if sent { "验证码已发送至新邮箱" } else { "SMTP 未配置，开发模式直接返回验证码" }});
    if !sent {
        resp["dev_code"] = json!(code);
    }
    Ok(Json(resp))
}

#[derive(Deserialize)]
pub struct VerifyBindEmailBody {
    pub email: String,
    pub code: String,
}

async fn verify_bind_email(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<VerifyBindEmailBody>,
) -> ApiResult<Json<Value>> {
    check_user_banned(&state.pool, &user.user_id).await?;
    let email = body.email.trim().to_ascii_lowercase();
    // 安全底线：无论验证码开关状态，都校验邮箱白名单与占用情况
    let whitelist = email_whitelist(&state.pool).await;
    check_email_whitelist(&email, &whitelist).map_err(|m| ApiError::bad_request("EMAIL_NOT_ALLOWED", m))?;
    let taken: Option<(String,)> = sqlx::query_as("SELECT id FROM user_emails WHERE email = ?")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if taken.is_some() {
        return Err(ApiError::conflict("EMAIL_TAKEN", "该邮箱已被绑定"));
    }

    // 邮箱验证码校验：仅当全局开关开启时要求。关闭则跳过，直接绑定。
    let mut used_code_id: Option<String> = None;
    if email_verification_enabled(&state.pool).await {
        let row = sqlx::query(
            "SELECT id, code_hash, expires_at, attempts, used_at FROM verification_codes
             WHERE email = ? AND purpose = 'bind_email' ORDER BY created_at DESC LIMIT 1",
        )
        .bind(&email)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::bad_request("CODE_INVALID", "验证码不存在，请先获取"))?;
        let id: String = row.get("id");
        let stored: String = row.get("code_hash");
        let expires_at: String = row.get("expires_at");
        let attempts: i64 = row.get("attempts");
        let used_at: Option<String> = row.get("used_at");
        if used_at.is_some() || expires_at < now() || attempts >= 5 {
            return Err(ApiError::bad_request("CODE_EXPIRED", "验证码已失效，请重新获取"));
        }
        let cand = sha256_hex(&format!("bind_email:{}:{}", email, body.code.trim()));
        if cand != stored {
            sqlx::query("UPDATE verification_codes SET attempts = attempts + 1 WHERE id = ?")
                .bind(&id)
                .execute(&state.pool)
                .await
                .ok();
            return Err(ApiError::bad_request("CODE_INVALID", "验证码错误"));
        }
        used_code_id = Some(id);
    }

    sqlx::query("INSERT INTO user_emails (id, user_id, email, is_primary, verified_at, created_at) VALUES (?, ?, ?, 0, ?, ?)")
        .bind(new_id("em"))
        .bind(&user.user_id)
        .bind(&email)
        .bind(now())
        .bind(now())
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let code_verified = used_code_id.is_some();
    if let Some(id) = used_code_id {
        sqlx::query("UPDATE verification_codes SET used_at = ? WHERE id = ?")
            .bind(now())
            .bind(&id)
            .execute(&state.pool)
            .await
            .ok();
    }
    audit(&state.pool, Some(&user.user_id), "account.email_bound", Some("user"), Some(&user.user_id), "local", json!({"email": email, "code_verified": code_verified})).await;
    Ok(Json(json!({"ok": true, "email": email})))
}

async fn set_primary_email(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let row = sqlx::query("SELECT email, verified_at FROM user_emails WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.user_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("邮箱不存在"))?;
    if row.get::<Option<String>, _>("verified_at").is_none() {
        return Err(ApiError::bad_request("EMAIL_UNVERIFIED", "邮箱尚未验证"));
    }
    let email: String = row.get("email");
    let mut tx = state.pool.begin().await.map_err(|e| ApiError::internal(e.to_string()))?;
    sqlx::query("UPDATE user_emails SET is_primary = 0 WHERE user_id = ?")
        .bind(&user.user_id)
        .execute(&mut *tx)
        .await
        .ok();
    sqlx::query("UPDATE user_emails SET is_primary = 1 WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.user_id)
        .execute(&mut *tx)
        .await
        .ok();
    sqlx::query("UPDATE users SET primary_email = ? WHERE id = ?")
        .bind(&email)
        .bind(&user.user_id)
        .execute(&mut *tx)
        .await
        .ok();
    tx.commit().await.map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "account.primary_email_changed", Some("user"), Some(&user.user_id), "local", json!({"email": email})).await;
    Ok(Json(json!({"ok": true, "primary_email": email})))
}

#[derive(Deserialize)]
pub struct RemoveEmailBody {
    pub password: String,
}

async fn remove_email(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(body): Json<RemoveEmailBody>,
) -> ApiResult<Json<Value>> {
    if !verify_user_password(&state, &user.user_id, &body.password).await? {
        return Err(ApiError::unauthorized("INVALID_PASSWORD", "当前密码错误"));
    }
    let row = sqlx::query("SELECT email, is_primary FROM user_emails WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.user_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("邮箱不存在"))?;
    if row.get::<i64, _>("is_primary") != 0 {
        return Err(ApiError::bad_request("PRIMARY_EMAIL", "不能解绑主邮箱，请先将其他邮箱设为主邮箱"));
    }
    let email_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_emails WHERE user_id = ? AND verified_at IS NOT NULL")
        .bind(&user.user_id)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    let oauth_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_oauth_accounts WHERE user_id = ?")
        .bind(&user.user_id)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    if email_count + oauth_count <= 1 {
        return Err(ApiError::bad_request("LAST_LOGIN_METHOD", "禁止解绑账号下唯一剩余的登录凭证"));
    }
    sqlx::query("DELETE FROM user_emails WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.user_id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "account.email_removed", Some("user"), Some(&user.user_id), "local", json!({"email": row.get::<String, _>("email")})).await;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct ProfileBody {
    pub nickname: String,
    #[serde(default)]
    pub bio: String,
    #[serde(default)]
    pub hide_on_leaderboard: bool,
}

async fn update_profile(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<ProfileBody>,
) -> ApiResult<Json<Value>> {
    let nickname = sanitize_text(&body.nickname, 24);
    let nick_len = nickname.chars().count();
    if nick_len < 2 || nick_len > 24 {
        return Err(ApiError::bad_request("INVALID_NICKNAME", "昵称长度需为 2–24 个字符"));
    }
    let bio = sanitize_text(&body.bio, 200);
    sqlx::query("UPDATE users SET nickname = ?, bio = ?, hide_on_leaderboard = ? WHERE id = ?")
        .bind(&nickname)
        .bind(&bio)
        .bind(if body.hide_on_leaderboard { 1 } else { 0 })
        .bind(&user.user_id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "account.profile_updated", Some("user"), Some(&user.user_id), "local", json!({"hide_on_leaderboard": body.hide_on_leaderboard})).await;
    Ok(Json(json!({"ok": true, "nickname": nickname, "bio": bio, "hide_on_leaderboard": body.hide_on_leaderboard})))
}

#[derive(Deserialize)]
pub struct ChangePasswordBody {
    pub old_password: String,
    pub new_password: String,
}

async fn change_password(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<ChangePasswordBody>,
) -> ApiResult<Json<Value>> {
    if !verify_user_password(&state, &user.user_id, &body.old_password).await? {
        return Err(ApiError::unauthorized("INVALID_PASSWORD", "当前密码错误"));
    }
    validate_password(&body.new_password, &user.email).map_err(|m| ApiError::bad_request("WEAK_PASSWORD", m))?;
    let new_hash = crate::db::hash_password(&body.new_password);
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(&new_hash)
        .bind(&user.user_id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    sqlx::query("DELETE FROM sessions WHERE user_id = ? AND id != ?")
        .bind(&user.user_id)
        .bind(&user.session_id)
        .execute(&state.pool)
        .await
        .ok();
    audit(&state.pool, Some(&user.user_id), "account.password_changed", Some("user"), Some(&user.user_id), "local", json!({})).await;
    Ok(Json(json!({"ok": true, "message": "密码已更新，其余设备的登录会话已失效"})))
}

async fn upload_avatar(
    State(state): State<AppState>,
    user: AuthUser,
    mut multipart: Multipart,
) -> ApiResult<Json<Value>> {
    let mut data: Option<Vec<u8>> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("file") {
            let bytes = field.bytes().await.map_err(|e| ApiError::bad_request("UPLOAD_FAILED", e.to_string()))?;
            data = Some(bytes.to_vec());
            break;
        }
    }
    let bytes = data.ok_or_else(|| ApiError::bad_request("NO_FILE", "请选择头像文件"))?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err(ApiError::bad_request("FILE_TOO_LARGE", "头像文件不能超过 2MB"));
    }
    if bytes.len() < 12 {
        return Err(ApiError::bad_request("INVALID_IMAGE", "无效的图片文件"));
    }
    let magic_ok = (bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]))
        || (bytes.starts_with(&[0xFF, 0xD8, 0xFF]))
        || (bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP");
    if !magic_ok {
        return Err(ApiError::bad_request("INVALID_IMAGE", "仅支持 PNG / JPEG / WebP 格式"));
    }
    let img = image::load_from_memory(&bytes).map_err(|_| ApiError::bad_request("INVALID_IMAGE", "图片解析失败"))?;
    let img = img.thumbnail(512, 512);
    let mut out = Vec::new();
    {
        let mut cursor = Cursor::new(&mut out);
        img.write_to(&mut cursor, image::ImageFormat::WebP)
            .map_err(|_| ApiError::bad_request("IMAGE_PROCESS_FAILED", "图片转码失败"))?;
    }
    let file_name = format!("{}_{}.webp", user.user_id, chrono::Utc::now().timestamp_millis());
    let dir = std::path::Path::new(&state.data_dir).join("avatars");
    std::fs::create_dir_all(&dir).map_err(|e| ApiError::internal(e.to_string()))?;
    std::fs::write(dir.join(&file_name), &out).map_err(|e| ApiError::internal(e.to_string()))?;
    let url = format!("/uploads/avatars/{}", file_name);
    sqlx::query("UPDATE users SET avatar_url = ? WHERE id = ?")
        .bind(&url)
        .bind(&user.user_id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "account.avatar_updated", Some("user"), Some(&user.user_id), "local", json!({"size": out.len()})).await;
    Ok(Json(json!({"ok": true, "avatar_url": url})))
}

async fn list_oauth(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let rows = sqlx::query("SELECT provider, provider_username, provider_avatar, bound_at FROM user_oauth_accounts WHERE user_id = ? ORDER BY bound_at DESC")
        .bind(&user.user_id)
        .fetch_all(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let accounts: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "provider": r.get::<String, _>("provider"),
                "provider_username": r.get::<Option<String>, _>("provider_username"),
                "provider_avatar": r.get::<Option<String>, _>("provider_avatar"),
                "bound_at": r.get::<String, _>("bound_at"),
            })
        })
        .collect();
    let mut providers = Vec::new();
    for p in ["github", "linuxdo"] {
        let cfg = get_setting_value(&state.pool, &format!("oauth_{}", p)).await.unwrap_or(Value::Null);
        providers.push(json!({
            "provider": p,
            "enabled": cfg.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false),
            "bound": accounts.iter().any(|a| a.get("provider").and_then(|v| v.as_str()) == Some(p)),
        }));
    }
    Ok(Json(json!({"accounts": accounts, "providers": providers})))
}

async fn unbind_oauth(
    State(state): State<AppState>,
    user: AuthUser,
    Path(provider): Path<String>,
) -> ApiResult<Json<Value>> {
    let row = sqlx::query("SELECT id FROM user_oauth_accounts WHERE user_id = ? AND provider = ?")
        .bind(&user.user_id)
        .bind(&provider)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let Some(row) = row else {
        return Err(ApiError::not_found("未绑定该第三方账号"));
    };
    let email_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_emails WHERE user_id = ? AND verified_at IS NOT NULL")
        .bind(&user.user_id)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    let oauth_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_oauth_accounts WHERE user_id = ?")
        .bind(&user.user_id)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    if email_count + oauth_count <= 1 {
        return Err(ApiError::bad_request("LAST_LOGIN_METHOD", "解绑后账号将没有任何可用登录方式"));
    }
    sqlx::query("DELETE FROM user_oauth_accounts WHERE id = ?")
        .bind(row.get::<String, _>("id"))
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "oauth.unbind", Some("user"), Some(&user.user_id), "local", json!({"provider": provider})).await;
    Ok(Json(json!({"ok": true})))
}

async fn list_sessions(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    let rows = sqlx::query("SELECT id, ip, user_agent, created_at, expires_at FROM sessions WHERE user_id = ? AND expires_at > ? ORDER BY created_at DESC")
        .bind(&user.user_id)
        .bind(now())
        .fetch_all(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows
        .iter()
        .map(|r| json!({
            "id": r.get::<String, _>("id"),
            "ip": r.get::<Option<String>, _>("ip"),
            "user_agent": r.get::<Option<String>, _>("user_agent"),
            "created_at": r.get::<String, _>("created_at"),
            "expires_at": r.get::<String, _>("expires_at"),
            "current": r.get::<String, _>("id") == user.session_id,
        }))
        .collect();
    Ok(Json(json!({"sessions": items})))
}
