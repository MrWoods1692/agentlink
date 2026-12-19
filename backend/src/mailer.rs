use lettre::message::{header::ContentType, Mailbox};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde_json::Value;
use std::time::Duration;

use crate::state::AppState;
use crate::util::{decrypt_secret, get_setting_value, sanitize_markdown};

pub struct SmtpConfig {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub encryption: String,
    pub username: String,
    pub auth_code: String,
    pub from_name: String,
    pub reply_to: String,
}

pub async fn smtp_config(state: &AppState) -> Option<SmtpConfig> {
    let v = get_setting_value(&state.pool, "smtp").await?;
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let auth_raw = s("auth_code");
    let auth_code = if auth_raw.starts_with("enc:v1:") {
        decrypt_secret(&auth_raw)
    } else {
        auth_raw
    };
    Some(SmtpConfig {
        enabled: v.get("enabled").and_then(|x| x.as_bool()).unwrap_or(false),
        host: s("host"),
        port: v.get("port").and_then(|x| x.as_u64()).unwrap_or(465) as u16,
        encryption: s("encryption"),
        username: s("username"),
        auth_code,
        from_name: if s("from_name").is_empty() { "AgentLink".to_string() } else { s("from_name") },
        reply_to: s("reply_to"),
    })
}

async fn send_html(state: &AppState, to: &str, subject: &str, html: String) -> Result<(), String> {
    let cfg = smtp_config(state)
        .await
        .ok_or_else(|| "SMTP 未配置".to_string())?;
    if !cfg.enabled || cfg.host.is_empty() || cfg.username.is_empty() || cfg.auth_code.is_empty() {
        return Err("SMTP 未启用或参数不完整".to_string());
    }
    let from_addr = if cfg.username.contains('@') {
        cfg.username.clone()
    } else {
        return Err("SMTP 发件人账号必须是邮箱地址".to_string());
    };
    let tls_params = TlsParameters::new(cfg.host.clone()).map_err(|e| e.to_string())?;
    let tls = if cfg.port == 465 || cfg.encryption == "ssl" {
        Tls::Wrapper(tls_params)
    } else {
        Tls::Required(tls_params)
    };
    let mailer = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&cfg.host)
        .port(cfg.port)
        .tls(tls)
        .credentials(Credentials::new(cfg.username.clone(), cfg.auth_code.clone()))
        .timeout(Some(Duration::from_secs(15)))
        .build();
    let from_mb = Mailbox::new(Some(cfg.from_name.clone()), from_addr.parse().map_err(|e| format!("发件地址无效: {}", e))?);
    let to_mb = Mailbox::new(None, to.parse().map_err(|e| format!("收件地址无效: {}", e))?);
    let mut builder = Message::builder()
        .from(from_mb)
        .to(to_mb)
        .subject(subject)
        .header(ContentType::TEXT_HTML);
    if !cfg.reply_to.trim().is_empty() {
        if let Ok(mb) = cfg.reply_to.parse::<Mailbox>() {
            builder = builder.reply_to(mb);
        }
    }
    let email = builder.body(html).map_err(|e| e.to_string())?;
    mailer.send(email).await.map_err(|e| e.to_string())?;
    Ok(())
}

/// Returns true when the email was actually handed to SMTP; false means dev fallback.
pub async fn send_code(state: &AppState, to: &str, code: &str, purpose_label: &str) -> bool {
    let site_name = match get_setting_value(&state.pool, "site_name").await {
        Some(Value::String(s)) => s,
        _ => "AgentLink".to_string(),
    };
    let html = format!(
        "<div style=\"font-family:Inter,Arial,sans-serif;background:#0B0D12;color:#E5E7EB;padding:32px;border-radius:12px\">\
         <h2 style=\"color:#22D3EE;margin:0 0 12px\">{site} · {purpose}</h2>\
         <p>你正在执行 <b>{purpose}</b> 操作，验证码 10 分钟内有效：</p>\
         <div style=\"font-family:monospace;font-size:32px;letter-spacing:8px;color:#FFFFFF;background:#121620;border:1px solid rgba(255,255,255,.1);padding:16px 20px;border-radius:10px;display:inline-block\">{code}</div>\
         <p style=\"color:#9CA3AF;margin-top:20px\">如非本人操作，请忽略本邮件。验证码最多尝试 5 次，请勿泄露给他人。</p></div>",
        site = sanitize_markdown(&site_name),
        purpose = sanitize_markdown(purpose_label),
        code = code
    );
    match send_html(state, to, &format!("{} · {}验证码", site_name, purpose_label), html).await {
        Ok(_) => true,
        Err(e) => {
            tracing::warn!("SMTP send failed ({}), falling back to dev code: {}", to, e);
            false
        }
    }
}

pub async fn send_test(state: &AppState, to: &str) -> Result<(), String> {
    let site_name = match get_setting_value(&state.pool, "site_name").await {
        Some(Value::String(s)) => s,
        _ => "AgentLink".to_string(),
    };
    let html = format!(
        "<div style=\"font-family:Inter,Arial,sans-serif;padding:24px\"><h2>{} SMTP 测试邮件</h2><p>如果你收到这封邮件，说明 SMTP / QQ 邮箱授权码配置正确，服务已热生效。</p></div>",
        sanitize_markdown(&site_name)
    );
    send_html(state, to, &format!("{} · SMTP 测试", site_name), html).await
}
