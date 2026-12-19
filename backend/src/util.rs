use aes_gcm::aead::{Aead, KeyInit, OsRng as AeadRng};
use aes_gcm::{Aes256Gcm, Nonce};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use rand::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const SESSION_COOKIE: &str = "al_session";

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub fn now_plus_secs(secs: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::seconds(secs)).to_rfc3339()
}

pub fn new_id(prefix: &str) -> String {
    let mut b = [0u8; 8];
    rand::thread_rng().fill_bytes(&mut b);
    format!("{}_{}", prefix, hex::encode(b))
}

pub fn random_token(nbytes: usize) -> String {
    let mut b = vec![0u8; nbytes];
    rand::thread_rng().fill_bytes(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}

pub fn sha256_hex(input: &str) -> String {
    let mut h = Sha256::new();
    h.update(input.as_bytes());
    hex::encode(h.finalize())
}

pub fn sha256_bytes(input: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(input);
    let out = h.finalize();
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&out);
    arr
}

pub fn b64(data: &[u8]) -> String {
    STANDARD.encode(data)
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    STANDARD.decode(s).ok()
}

pub fn master_key() -> [u8; 32] {
    let raw = std::env::var("AGENTLINK_MASTER_KEY")
        .unwrap_or_else(|_| "agentlink-dev-master-key-change-me-in-production".to_string());
    sha256_bytes(raw.as_bytes())
}

/// Encrypt a secret with AES-256-GCM. Output format: `enc:v1:<base64(nonce || ciphertext)>`
pub fn encrypt_secret(plain: &str) -> String {
    let key = master_key();
    let cipher = Aes256Gcm::new_from_slice(&key).expect("valid key length");
    let mut nonce_bytes = [0u8; 12];
    AeadRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ct = cipher.encrypt(nonce, plain.as_bytes()).expect("encryption");
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    format!("enc:v1:{}", STANDARD.encode(out))
}

pub fn decrypt_secret(stored: &str) -> String {
    if let Some(rest) = stored.strip_prefix("enc:v1:") {
        let raw = match STANDARD.decode(rest) {
            Ok(v) => v,
            Err(_) => return String::new(),
        };
        if raw.len() < 13 {
            return String::new();
        }
        let key = master_key();
        let cipher = Aes256Gcm::new_from_slice(&key).expect("valid key length");
        let nonce = Nonce::from_slice(&raw[..12]);
        match cipher.decrypt(nonce, &raw[12..]) {
            Ok(pt) => String::from_utf8_lossy(&pt).to_string(),
            Err(_) => String::new(),
        }
    } else {
        stored.to_string()
    }
}

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: String,
    pub message: String,
    pub extra: serde_json::Map<String, Value>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &str, message: impl Into<String>) -> Self {
        Self {
            status,
            code: code.to_string(),
            message: message.into(),
            extra: serde_json::Map::new(),
        }
    }
    pub fn with(mut self, key: &str, value: Value) -> Self {
        self.extra.insert(key.to_string(), value);
        self
    }
    pub fn bad_request(code: &str, msg: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, msg)
    }
    pub fn unauthorized(code: &str, msg: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, code, msg)
    }
    pub fn forbidden(code: &str, msg: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, code, msg)
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "NOT_FOUND", msg)
    }
    pub fn conflict(code: &str, msg: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, code, msg)
    }
    pub fn too_many(code: &str, msg: impl Into<String>) -> Self {
        Self::new(StatusCode::TOO_MANY_REQUESTS, code, msg)
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR", msg)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let message = if self.status.is_server_error() {
            tracing::error!(error = %self.message, "request failed");
            "服务暂时无法处理请求，请稍后重试".to_string()
        } else {
            self.message
        };
        let mut body = serde_json::Map::new();
        body.insert("error".into(), Value::String(self.code));
        body.insert("message".into(), Value::String(message));
        for (k, v) in self.extra {
            body.insert(k, v);
        }
        (self.status, Json(Value::Object(body))).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

pub fn client_ip(headers: &HeaderMap) -> String {
    if let Some(v) = headers.get("x-forwarded-for") {
        if let Ok(s) = v.to_str() {
            if let Some(first) = s.split(',').next() {
                let t = first.trim();
                if !t.is_empty() {
                    return t.to_string();
                }
            }
        }
    }
    if let Some(v) = headers.get("x-real-ip") {
        if let Ok(s) = v.to_str() {
            if !s.trim().is_empty() {
                return s.trim().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

pub const DEFAULT_EMAIL_WHITELIST: &[&str] = &[
    "gmail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "icloud.com",
    "me.com",
    "proton.me",
    "protonmail.com",
    "qq.com",
    "vip.qq.com",
    "163.com",
    "126.com",
    "yeah.net",
    "foxmail.com",
    "sina.com",
    "sohu.com",
    "yahoo.com",
    "139.com",
    "189.cn",
    "aliyun.com",
];

const DISPOSABLE_DOMAINS: &[&str] = &[
    "mailinator.com",
    "10minutemail.com",
    "tempmail.com",
    "guerrillamail.com",
    "yopmail.com",
    "throwawaymail.com",
    "sharklasers.com",
    "trashmail.com",
    "dispostable.com",
    "maildrop.cc",
];

pub fn is_valid_email(email: &str) -> bool {
    let email = email.trim();
    if email.len() < 6 || email.len() > 254 || email.contains(char::is_whitespace) {
        return false;
    }
    let parts: Vec<&str> = email.split('@').collect();
    if parts.len() != 2 {
        return false;
    }
    let (local, domain) = (parts[0], parts[1]);
    if local.is_empty() || domain.is_empty() || !domain.contains('.') {
        return false;
    }
    if local.len() > 64 || local.starts_with('.') || local.ends_with('.') || local.contains("..") {
        return false;
    }
    let local_ok = local
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "._%+-".contains(c));
    let domain_ok = domain
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    local_ok && domain_ok && !domain.starts_with('-') && !domain.ends_with('-')
}

pub fn email_domain(email: &str) -> String {
    email
        .rsplit('@')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

pub fn check_email_whitelist(email: &str, whitelist: &[String]) -> Result<(), String> {
    if !is_valid_email(email) {
        return Err("邮箱格式不正确".into());
    }
    let domain = email_domain(email);
    if DISPOSABLE_DOMAINS.contains(&domain.as_str()) {
        return Err("不支持临时/一次性邮箱，请使用知名邮箱服务商".into());
    }
    let allowed = whitelist.iter().any(|d| d.eq_ignore_ascii_case(&domain));
    if !allowed {
        return Err(format!(
            "邮箱域名 {} 不在允许的知名邮箱白名单内（如 gmail.com / outlook.com / qq.com / 163.com）",
            domain
        ));
    }
    Ok(())
}

const WEAK_PASSWORDS: &[&str] = &[
    "password",
    "password1",
    "password123",
    "password1234",
    "1234567890",
    "12345678910",
    "qwerty12345",
    "qwertyuiop",
    "abc123456",
    "iloveyou",
    "admin12345",
    "administrator",
    "letmein123",
    "welcome123",
    "changeme123",
    "agentlink123",
    "passw0rd123",
    "p@ssw0rd123",
    "1q2w3e4r5t",
    "1qaz2wsx3edc",
    "zaq12wsx",
    "q1w2e3r4t5",
    "asdfghjkl",
    "zxcvbnm123",
    "0000000000",
    "1111111111",
    "8888888888",
    "a123456789",
    "aa123456789",
    "abc123456789",
    "qwer123456",
    "woshishui123",
];

const SEQUENCES: &[&str] = &[
    "0123456789",
    "1234567890",
    "abcdefghijklmnopqrstuvwxyz",
    "qwertyuiop",
    "asdfghjkl",
    "zxcvbnm",
    "qazwsx",
    "1qaz2wsx",
    "1q2w3e4r",
];

/// Strict password policy, mirrored on the frontend.
pub fn validate_password(password: &str, email: &str) -> Result<(), String> {
    let len = password.chars().count();
    if len < 10 || len > 64 {
        return Err("密码长度必须为 10 到 64 位".into());
    }
    if password.chars().any(|c| c.is_whitespace()) {
        return Err("密码不能包含空白字符".into());
    }
    let has_upper = password.chars().any(|c| c.is_ascii_uppercase());
    let has_lower = password.chars().any(|c| c.is_ascii_lowercase());
    let has_digit = password.chars().any(|c| c.is_ascii_digit());
    let has_special = password
        .chars()
        .any(|c| !c.is_ascii_alphanumeric() && !c.is_whitespace());
    let classes = [has_upper, has_lower, has_digit, has_special]
        .iter()
        .filter(|b| **b)
        .count();
    if classes < 3 {
        return Err("密码必须至少包含大写字母、小写字母、数字、特殊符号中的 3 类".into());
    }
    let lower = password.to_ascii_lowercase();
    if WEAK_PASSWORDS.contains(&lower.as_str()) {
        return Err("密码过于常见，请更换更强的密码".into());
    }
    // long repeated characters
    let chars: Vec<char> = lower.chars().collect();
    let mut run = 1;
    for i in 1..chars.len() {
        if chars[i] == chars[i - 1] {
            run += 1;
            if run >= 4 {
                return Err("密码不能包含 4 个及以上连续重复字符".into());
            }
        } else {
            run = 1;
        }
    }
    // ascending/descending numeric or alphabet sequences (length >= 5)
    for w in lower.as_bytes().windows(5) {
        let nums: Vec<i32> = w.iter().map(|c| *c as i32).collect();
        let ascending = nums.windows(2).all(|p| p[1] - p[0] == 1);
        let descending = nums.windows(2).all(|p| p[0] - p[1] == 1);
        if (ascending || descending) && w.iter().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase())
        {
            // allow alphabet runs only if 5+ chars, digits 5+
            return Err("密码不能包含连续的递增/递减字符序列（如 12345 / abcde）".into());
        }
    }
    for seq in SEQUENCES {
        for w in seq.as_bytes().windows(4) {
            let frag = std::str::from_utf8(w).unwrap_or("");
            if frag.len() >= 4 && lower.contains(frag) {
                return Err("密码不能包含键盘序列或常见连续序列（如 qwerty / asdf）".into());
            }
        }
    }
    let email_l = email.trim().to_ascii_lowercase();
    if !email_l.is_empty() {
        if password.to_ascii_lowercase() == email_l {
            return Err("密码不能与邮箱相同".into());
        }
        let prefix = email_l.split('@').next().unwrap_or("");
        if prefix.len() >= 4 && password.to_ascii_lowercase().contains(prefix) {
            return Err("密码不能包含邮箱前缀".into());
        }
    }
    Ok(())
}

pub async fn get_setting_raw(
    pool: &sqlx::SqlitePool,
    key: &str,
) -> Result<Option<(String, bool, bool)>, sqlx::Error> {
    let row: Option<(String, i64, i64)> = sqlx::query_as(
        "SELECT value_json, is_encrypted, is_public FROM site_settings WHERE key = ?",
    )
    .bind(key)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(v, e, p)| (v, e != 0, p != 0)))
}

pub async fn get_setting_value(pool: &sqlx::SqlitePool, key: &str) -> Option<Value> {
    let (raw, encrypted, _) = get_setting_raw(pool, key).await.ok()??;
    if encrypted {
        let plain = decrypt_secret(&raw);
        if plain.is_empty() {
            return None;
        }
        return Some(Value::String(plain));
    }
    serde_json::from_str(&raw).ok()
}

/// 全局开关：是否需要通过邮箱验证码进行身份验证（重置密码、绑定邮箱）。
/// 默认开启；只有显式设置为 false 时才关闭，避免旧环境缺少该设置时误关闭。
pub async fn email_verification_enabled(pool: &sqlx::SqlitePool) -> bool {
    !matches!(
        get_setting_value(pool, "email_verification_enabled").await,
        Some(Value::Bool(false))
    )
}

pub async fn set_setting(
    pool: &sqlx::SqlitePool,
    key: &str,
    value: &Value,
    encrypted: bool,
    is_public: bool,
    updated_by: Option<&str>,
) -> Result<(), sqlx::Error> {
    let stored = if encrypted {
        let plain = match value {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        Value::String(encrypt_secret(&plain)).to_string()
    } else {
        value.to_string()
    };
    sqlx::query(
        "INSERT INTO site_settings (key, value_json, is_encrypted, is_public, updated_by, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, is_encrypted = excluded.is_encrypted,
           is_public = excluded.is_public, updated_by = excluded.updated_by, updated_at = excluded.updated_at",
    )
    .bind(key)
    .bind(stored)
    .bind(if encrypted { 1 } else { 0 })
    .bind(if is_public { 1 } else { 0 })
    .bind(updated_by)
    .bind(now())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn admin_contact_email(pool: &sqlx::SqlitePool) -> String {
    match get_setting_value(pool, "admin_contact_email").await {
        Some(Value::String(s)) if !s.trim().is_empty() => s,
        _ => String::new(),
    }
}

pub async fn email_whitelist(pool: &sqlx::SqlitePool) -> Vec<String> {
    match get_setting_value(pool, "email_whitelist").await {
        Some(Value::Array(arr)) => arr
            .into_iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect(),
        _ => DEFAULT_EMAIL_WHITELIST.iter().map(|s| s.to_string()).collect(),
    }
}

pub async fn audit(
    pool: &sqlx::SqlitePool,
    actor_user_id: Option<&str>,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    ip: &str,
    detail: Value,
) {
    let _ = sqlx::query(
        "INSERT INTO audit_logs (id, actor_user_id, action, target_type, target_id, ip, detail_json, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(new_id("aud"))
    .bind(actor_user_id)
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(ip)
    .bind(detail.to_string())
    .bind(now())
    .execute(pool)
    .await;
}

pub async fn issue_captcha_token(
    pool: &sqlx::SqlitePool,
    action: &str,
    ip: &str,
) -> Result<String, sqlx::Error> {
    let token = random_token(24);
    let hash = sha256_hex(&token);
    sqlx::query(
        "INSERT INTO captcha_tokens (token_hash, action, ip, expires_at, used, created_at) VALUES (?, ?, ?, ?, 0, ?)",
    )
    .bind(&hash)
    .bind(action)
    .bind(ip)
    .bind(now_plus_secs(300))
    .bind(now())
    .execute(pool)
    .await?;
    Ok(token)
}

pub async fn consume_captcha_token(
    pool: &sqlx::SqlitePool,
    token: &str,
    action: &str,
    ip: &str,
) -> Result<(), ApiError> {
    if token.trim().is_empty() {
        return Err(ApiError::bad_request("CAPTCHA_REQUIRED", "请先完成滑块人机验证"));
    }
    let hash = sha256_hex(token.trim());
    let row: Option<(String, String, String, i64)> = sqlx::query_as(
        "SELECT action, COALESCE(ip,''), expires_at, used FROM captcha_tokens WHERE token_hash = ?",
    )
    .bind(&hash)
    .fetch_optional(pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let Some((act, stored_ip, expires_at, used)) = row else {
        return Err(ApiError::bad_request("CAPTCHA_INVALID", "人机验证无效，请重试"));
    };
    if used != 0 || act != action {
        return Err(ApiError::bad_request("CAPTCHA_INVALID", "人机验证已失效，请重试"));
    }
    if expires_at < now() {
        return Err(ApiError::bad_request("CAPTCHA_EXPIRED", "人机验证已过期，请重试"));
    }
    if stored_ip != ip && !stored_ip.is_empty() {
        return Err(ApiError::bad_request("CAPTCHA_INVALID", "人机验证来源不匹配，请重试"));
    }
    sqlx::query("UPDATE captcha_tokens SET used = 1 WHERE token_hash = ?")
        .bind(&hash)
        .execute(pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(())
}

pub async fn banned_body(pool: &sqlx::SqlitePool, reason: Option<String>, until: Option<String>) -> ApiError {
    let admin_email = admin_contact_email(pool).await;
    ApiError::forbidden(
        "ACCOUNT_BANNED",
        "该账号已被管理员封禁，请找管理员申请解封。",
    )
    .with("admin_email", json!(admin_email))
    .with("reason", json!(reason))
    .with("banned_until", json!(until))
}

/// Strip HTML tags / control chars for short plain-text fields (nickname, node name, remarks).
pub fn sanitize_text(input: &str, max_chars: usize) -> String {
    let stripped: String = input
        .chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .collect();
    let no_tags = stripped
        .replace('<', "＜")
        .replace('>', "＞")
        .trim()
        .to_string();
    no_tags.chars().take(max_chars).collect()
}

/// Naive but strict markdown sanitizer: escapes raw HTML, keeps a tiny markdown subset for render.
pub fn sanitize_markdown(input: &str) -> String {
    let cleaned = input.replace('\0', "");
    cleaned
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn encode_state() -> String {
    URL_SAFE_NO_PAD.encode({
        let mut b = [0u8; 24];
        rand::thread_rng().fill_bytes(&mut b);
        b
    })
}
