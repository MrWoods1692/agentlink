use argon2::password_hash::{rand_core::OsRng as PwOsRng, PasswordHasher, SaltString};
use argon2::Argon2;
use serde_json::{json, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::str::FromStr;

use crate::util::{get_setting_value, new_id, now, set_setting, validate_password, DEFAULT_EMAIL_WHITELIST};

pub fn hash_password(password: &str) -> String {
    let salt = SaltString::generate(&mut PwOsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .unwrap_or_else(|_| format!("invalid:{}", password.len()))
}

pub async fn init_db(path: &str) -> Result<SqlitePool, Box<dyn std::error::Error>> {
    if let Some(parent) = std::path::Path::new(path).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.replace('\\', "/")))?
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(std::time::Duration::from_secs(8));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await?;
    sqlx::raw_sql(include_str!("schema.sql")).execute(&pool).await?;
    // Lightweight migration for databases created before session revocation support.
    let _ = sqlx::raw_sql("ALTER TABLE sessions ADD COLUMN revoked INTEGER NOT NULL DEFAULT 0;")
        .execute(&pool)
        .await;
    // Lightweight migration for databases created before username login support.
    let _ = sqlx::raw_sql("ALTER TABLE users ADD COLUMN username TEXT;")
        .execute(&pool)
        .await;
    let _ = sqlx::raw_sql("CREATE UNIQUE INDEX IF NOT EXISTS idx_users_username ON users(username);")
        .execute(&pool)
        .await;
    migrate_page_configs_no_version(&pool).await?;
    // 注册改为申请审批制、并移除邮箱验证码/邮件发件能力后，旧的验证码表与配置项不再需要。
    let _ = sqlx::raw_sql("DROP TABLE IF EXISTS verification_codes;")
        .execute(&pool)
        .await;
    sqlx::query("DELETE FROM site_settings WHERE key IN ('email_verification_enabled', 'smtp')")
        .execute(&pool)
        .await?;
    // Seed defaults BEFORE writing migration markers: seed_settings only runs on an empty
    // table, so writing any setting here first would skip every default on a fresh database.
    seed_user_types(&pool).await?;
    seed_settings(&pool).await?;
    migrate_auth_register_copy_v106(&pool).await?;
    // Insert new defaults even when an existing installation already has settings.
    set_setting(&pool, "register_daily_limit", &json!(0), false, true, None).await?;
    Ok(pool)
}

/// Legacy page CMS stored draft/published states and version snapshots. Keep only the
/// live sections: rebuild the table without `version`/`status` and drop the history table.
async fn migrate_page_configs_no_version(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    let legacy_columns: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('page_configs') WHERE name IN ('version', 'status')",
    )
    .fetch_one(pool)
    .await?;
    if legacy_columns == 0 {
        sqlx::raw_sql("DROP TABLE IF EXISTS page_config_history;")
            .execute(pool)
            .await?;
        return Ok(());
    }
    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS page_configs_new (
            id TEXT PRIMARY KEY,
            page_slug TEXT NOT NULL,
            section_key TEXT NOT NULL,
            content_json TEXT NOT NULL,
            updated_by TEXT,
            updated_at TEXT NOT NULL,
            UNIQUE(page_slug, section_key)
        );",
    )
    .execute(pool)
    .await?;
    sqlx::raw_sql(
        "DELETE FROM page_configs_new;
         INSERT INTO page_configs_new (id, page_slug, section_key, content_json, updated_by, updated_at)
         SELECT id, page_slug, section_key, content_json, updated_by, updated_at
         FROM page_configs p
         WHERE p.status = 'published'
            OR (p.status = 'draft' AND NOT EXISTS (
                SELECT 1 FROM page_configs q
                WHERE q.page_slug = p.page_slug AND q.section_key = p.section_key AND q.status = 'published'
            ));",
    )
    .execute(pool)
    .await?;
    sqlx::raw_sql(
        "DROP TABLE page_configs;
         ALTER TABLE page_configs_new RENAME TO page_configs;
         DROP TABLE IF EXISTS page_config_history;",
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn table_empty(pool: &SqlitePool, table: &str) -> bool {
    let sql = format!("SELECT COUNT(*) AS c FROM {}", table);
    sqlx::query(&sql)
        .fetch_one(pool)
        .await
        .map(|r| r.get::<i64, _>("c") == 0)
        .unwrap_or(true)
}

pub async fn seed(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    // Only real configuration defaults are seeded. No users, relays or announcements
    // are fabricated; all of those must come from real registrations/heartbeats/admin actions.
    seed_user_types(pool).await?;
    seed_settings(pool).await?;
    migrate_download_links_installer(pool).await?;
    migrate_download_links_v102(pool).await?;
    migrate_download_links_v104(pool).await?;
    migrate_download_links_v105(pool).await?;
    seed_pages(pool).await?;
    seed_about_page(pool).await?;
    // One-time migration: remove rows written by the old demo-data seeder.
    // Runs after seed_settings so its marker does not suppress normal site defaults.
    cleanup_legacy_demo_data(pool).await?;
    bootstrap_admin_from_env(pool).await?;
    Ok(())
}

/// Add the Windows installer asset and an empty admin-managed mirror list to existing
/// installations. Existing admin-configured links are preserved; only missing keys are
/// added and the stale v1.0.0 version is advanced.
async fn migrate_download_links_installer(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    if get_setting_value(pool, "download_installer_migrated").await.is_some() {
        return Ok(());
    }
    const SETUP_URL: &str = "https://github.com/MrWoods1692/agentlink/releases/latest/download/AgentLink-Setup-1.0.2-x64.exe";
    if let Some(existing) = get_setting_value(pool, "download_links").await {
        if let Some(obj) = existing.as_object() {
            let mut next = obj.clone();
            next.entry("windows_installer_x64").or_insert_with(|| json!(SETUP_URL));
            next.entry("windows_installer_arm64").or_insert_with(|| json!(SETUP_URL));
            next.entry("mirrors").or_insert_with(|| json!([]));
            if next.get("version").and_then(|v| v.as_str()) == Some("v1.0.0") {
                next.insert("version".into(), json!("v1.0.1"));
            }
            set_setting(pool, "download_links", &Value::Object(next), false, true, None).await?;
        }
    }
    // Keep existing CMS copy accurate: Windows now ships a graphical installer.
    sqlx::query(
        "UPDATE page_configs SET content_json = replace(content_json, ?, ?)
         WHERE page_slug = 'download' AND section_key = 'download'",
    )
    .bind("下载并解压对应平台的 agentlink 可执行文件")
    .bind("Windows 下载可视化安装器并跟随向导完成安装；其他平台下载对应二进制文件")
    .execute(pool)
    .await?;
    set_setting(pool, "download_installer_migrated", &json!(true), false, false, None).await?;
    Ok(())
}

/// Advance existing installations to v1.0.2: the new installer performs device binding
/// inside the wizard. Only stale asset URLs are replaced; admin-configured mirrors stay.
async fn migrate_download_links_v102(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    if get_setting_value(pool, "download_v102_migrated").await.is_some() {
        return Ok(());
    }
    if let Some(existing) = get_setting_value(pool, "download_links").await {
        if let Some(obj) = existing.as_object() {
            let mut next = obj.clone();
            for key in ["windows_installer_x64", "windows_installer_arm64"] {
                if let Some(url) = next.get(key).and_then(|v| v.as_str()) {
                    let updated = url.replace("AgentLink-Setup-1.0.1-x64.exe", "AgentLink-Setup-1.0.2-x64.exe");
                    if updated != url {
                        next.insert(key.to_string(), json!(updated));
                    }
                }
            }
            if next.get("version").and_then(|v| v.as_str()) == Some("v1.0.1") {
                next.insert("version".into(), json!("v1.0.2"));
            }
            set_setting(pool, "download_links", &Value::Object(next), false, true, None).await?;
        }
    }
    set_setting(pool, "download_v102_migrated", &json!(true), false, false, None).await?;
    Ok(())
}

async fn migrate_download_links_v104(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    if get_setting_value(pool, "download_v104_migrated").await.is_some() {
        return Ok(());
    }
    if let Some(existing) = get_setting_value(pool, "download_links").await {
        if let Some(obj) = existing.as_object() {
            let mut next = obj.clone();
            for value in next.values_mut() {
                if let Some(url) = value.as_str() {
                    if url.contains("AgentLink-Setup-") {
                        *value = json!(url.replace("AgentLink-Setup-1.0.2-x64.exe", "AgentLink-Setup-1.0.4-x64.exe"));
                    }
                }
            }
            next.insert("version".into(), json!("v1.0.4"));
            set_setting(pool, "download_links", &Value::Object(next), false, true, None).await?;
        }
    }
    set_setting(pool, "download_v104_migrated", &json!(true), false, false, None).await?;
    Ok(())
}

async fn migrate_download_links_v105(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    if get_setting_value(pool, "download_v105_migrated").await.is_some() {
        return Ok(());
    }
    if let Some(existing) = get_setting_value(pool, "download_links").await {
        if let Some(obj) = existing.as_object() {
            let mut next = obj.clone();
            for value in next.values_mut() {
                if let Some(url) = value.as_str() {
                    if url.contains("AgentLink-Setup-") {
                        *value = json!(url.replace("AgentLink-Setup-1.0.4-x64.exe", "AgentLink-Setup-1.0.5-x64.exe"));
                    }
                }
            }
            next.insert("version".into(), json!("v1.0.5"));
            set_setting(pool, "download_links", &Value::Object(next), false, true, None).await?;
        }
    }
    set_setting(pool, "download_v105_migrated", &json!(true), false, false, None).await?;
    Ok(())
}

const LEGACY_DEMO_EMAILS: &[&str] = &[
    "admin@agentlink.dev",
    "lin@proton.me",
    "mira@outlook.com",
    "chen@163.com",
    "sora@gmail.com",
    "nord@protonmail.com",
    "ana@icloud.com",
];

const LEGACY_DEMO_NODE_NAMES: &[&str] = &[
    "AgentLink 华北核心 · 北京",
    "AgentLink 华东核心 · 上海",
    "AgentLink 华南核心 · 广州",
    "AgentLink 西南核心 · 成都",
    "AgentLink 香港边缘",
    "AgentLink 东京边缘",
    "AgentLink 新加坡边缘",
    "AgentLink 法兰克福边缘",
    "AgentLink 美东边缘",
    "AgentLink 悉尼边缘",
    "AgentLink 伦敦边缘",
    "AgentLink 圣保罗边缘",
    "西南极客节点",
    "江城节点",
    "长安节点",
    "彩云节点",
    "Maple Relay",
    "Southern Cross",
    "Andes Relay",
    "Kansai Relay",
    "Harbin Edge",
];

const LEGACY_DEMO_ANNOUNCEMENTS: &[&str] = &[
    "AgentLink v1.0 正式发布：全部功能免费",
    "中继节点地图与贡献排行榜上线",
    "安全提醒：请妥善保管 Device Key",
];

async fn delete_user_with_related(
    pool: &SqlitePool,
    id: &str,
    email: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    sqlx::query("DELETE FROM announcement_reads WHERE user_id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM oauth_states WHERE user_id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM audit_logs WHERE actor_user_id = ? OR target_id = ?")
        .bind(id)
        .bind(id)
        .execute(pool)
        .await?;
    // relay_nodes.user_id has no FK; delete explicitly so traffic rows cascade.
    sqlx::query("DELETE FROM relay_nodes WHERE user_id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    if let Some(email) = email {
        sqlx::query("DELETE FROM login_failures WHERE email = ?")
            .bind(email)
            .execute(pool)
            .await?;
    }
    // Cascades: user_emails, device_keys, devices, sessions, oauth accounts.
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Remove rows created by the historical seed routine or smoke tests. Runs once per
/// database and is idempotent; a marker in `site_settings` prevents deleting a real
/// user who later registers with one of the old demo email addresses.
async fn cleanup_legacy_demo_data(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    let done: Option<String> = sqlx::query_scalar(
        "SELECT value_json FROM site_settings WHERE key = 'legacy_demo_data_removed'",
    )
    .fetch_optional(pool)
    .await?;
    if done.is_some() {
        return Ok(());
    }

    for email in LEGACY_DEMO_EMAILS {
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM users WHERE primary_email = ?")
            .bind(*email)
            .fetch_all(pool)
            .await?;
        for id in ids {
            delete_user_with_related(pool, &id, Some(email)).await?;
        }
    }

    // Smoke-test leftovers, if any test run ever targeted this database.
    let smoke_users: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, primary_email FROM users WHERE nickname IN ('SmokeUser', 'Smoke Tester') OR primary_email LIKE 'smoke%@gmail.com'",
    )
    .fetch_all(pool)
    .await?;
    for (id, email) in smoke_users {
        delete_user_with_related(pool, &id, Some(&email)).await?;
    }

    // Nodes seeded without a device (official + community demo rows).
    for name in LEGACY_DEMO_NODE_NAMES {
        sqlx::query("DELETE FROM relay_nodes WHERE device_id IS NULL AND node_name = ?")
            .bind(*name)
            .execute(pool)
            .await?;
    }

    for title in LEGACY_DEMO_ANNOUNCEMENTS {
        sqlx::query(
            "DELETE FROM announcement_reads WHERE announcement_id IN (SELECT id FROM announcements WHERE title = ?)",
        )
        .bind(*title)
        .execute(pool)
        .await?;
        sqlx::query("DELETE FROM announcements WHERE title = ?")
            .bind(*title)
            .execute(pool)
            .await?;
    }

    // Smoke-test relay nodes and announcements.
    sqlx::query("DELETE FROM relay_nodes WHERE node_name = 'Smoke Test Node'")
        .execute(pool)
        .await?;
    sqlx::query(
        "DELETE FROM announcement_reads WHERE announcement_id IN (SELECT id FROM announcements WHERE title LIKE 'Smoke 公告%')",
    )
    .execute(pool)
    .await?;
    sqlx::query("DELETE FROM announcements WHERE title LIKE 'Smoke 公告%'")
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM user_types WHERE code = 'smoke_type'")
        .execute(pool)
        .await?;

    // Placeholder / smoke-test site settings.
    sqlx::query(
        "UPDATE site_settings SET value_json = '\"\"' WHERE key = 'admin_contact_email' AND value_json IN ('\"admin@agentlink.dev\"', '\"support@agentlink.dev\"')",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "UPDATE site_settings SET value_json = '\"面向 AI Agent 的端到端加密远程控制与分布式中继平台\"' WHERE key = 'site_tagline' AND value_json = '\"smoke tagline\"'",
    )
    .execute(pool)
    .await?;

    set_setting(
        pool,
        "legacy_demo_data_removed",
        &Value::Bool(true),
        false,
        false,
        None,
    )
    .await?;
    tracing::info!("legacy demo users, relays, traffic and announcements removed");
    Ok(())
}

/// Create the first administrator only when explicitly configured via environment.
/// There is no built-in default account or default password.
async fn bootstrap_admin_from_env(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    let username = std::env::var("AGENTLINK_ADMIN_USERNAME").unwrap_or_default();
    let email = std::env::var("AGENTLINK_ADMIN_EMAIL").unwrap_or_default();
    let password = std::env::var("AGENTLINK_ADMIN_PASSWORD").unwrap_or_default();
    if username.is_empty() && email.is_empty() && password.is_empty() {
        return Ok(());
    }
    if username.is_empty() || email.is_empty() || password.is_empty() {
        return Err("AGENTLINK_ADMIN_USERNAME / AGENTLINK_ADMIN_EMAIL / AGENTLINK_ADMIN_PASSWORD must be set together".into());
    }
    if !email.contains('@') {
        return Err("AGENTLINK_ADMIN_EMAIL is not a valid email address".into());
    }
    validate_password(&password, &email)
        .map_err(|m| std::io::Error::new(std::io::ErrorKind::InvalidInput, m))?;

    let exists: Option<String> = sqlx::query_scalar(
        "SELECT id FROM users WHERE primary_email = ? OR username = ? LIMIT 1",
    )
    .bind(&email)
    .bind(&username)
    .fetch_optional(pool)
    .await?;
    if exists.is_some() {
        return Ok(());
    }

    let admin_type_id: i64 = sqlx::query_scalar("SELECT id FROM user_types WHERE code = 'admin'")
        .fetch_one(pool)
        .await?;
    let id = new_id("usr");
    let ts = now();
    sqlx::query(
        "INSERT INTO users (id, username, primary_email, password_hash, nickname, bio, role, user_type_id, status, created_at)
         VALUES (?, ?, ?, ?, ?, '', 'superadmin', ?, 'active', ?)",
    )
    .bind(&id)
    .bind(&username)
    .bind(&email)
    .bind(hash_password(&password))
    .bind(&username)
    .bind(admin_type_id)
    .bind(&ts)
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO user_emails (id, user_id, email, is_primary, verified_at, created_at) VALUES (?, ?, ?, 1, ?, ?)",
    )
    .bind(new_id("em"))
    .bind(&id)
    .bind(&email)
    .bind(&ts)
    .bind(&ts)
    .execute(pool)
    .await?;
    tracing::info!("bootstrap superadmin created from environment: {}", username);
    Ok(())
}

async fn seed_user_types(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    if !table_empty(pool, "user_types").await {
        return Ok(());
    }
    for (code, name, rpm, timeout, relay, unlimited) in [
        ("free", "普通用户", 0, 300, 1, 0),
        ("contributor", "核心贡献者", 600, 600, 1, 0),
        ("restricted", "受限观察", 30, 30, 0, 0),
        ("admin", "管理员", 0, 0, 1, 1),
    ] {
        sqlx::query(
            "INSERT INTO user_types (code, name, api_rpm, max_exec_timeout_sec, allow_relay, is_admin_unlimited, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(code)
        .bind(name)
        .bind(rpm)
        .bind(timeout)
        .bind(relay)
        .bind(unlimited)
        .bind(now())
        .execute(pool)
        .await?;
    }
    Ok(())
}

async fn seed_settings(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    if !table_empty(pool, "site_settings").await {
        return Ok(());
    }
    let public_defaults: Vec<(&str, Value)> = vec![
        ("site_name", json!("AgentLink")),
        ("site_tagline", json!("面向 AI Agent 的端到端加密远程控制与分布式中继平台")),
        ("admin_contact_email", json!("")),
        ("seo_title", json!("AgentLink — 让 Agent 安全触达每一台电脑")),
        ("seo_description", json!("AgentLink 为 AI Agent 与开发者提供跨平台、低占用、端到端加密的远程终端控制与分布式中继网络。全部功能免费，不限设备数量。")),
        ("seo_keywords", json!("AgentLink,AI Agent,远程控制,E2EE,中继网络,Rust CLI,Web Terminal")),
        ("brand_logo_url", json!("")),
        ("favicon_url", json!("")),
        ("register_enabled", json!(true)),
        ("captcha_enabled", json!(true)),
        ("email_whitelist", json!(DEFAULT_EMAIL_WHITELIST)),
        ("download_links", json!({
            "windows_x64": "https://github.com/MrWoods1692/agentlink/releases/latest/download/agentlink-x86_64-pc-windows-msvc.exe",
            "windows_arm64": "https://github.com/MrWoods1692/agentlink/releases/latest/download/agentlink-x86_64-pc-windows-msvc.exe",
            "windows_installer_x64": "https://github.com/MrWoods1692/agentlink/releases/latest/download/AgentLink-Setup-1.0.2-x64.exe",
            "windows_installer_arm64": "https://github.com/MrWoods1692/agentlink/releases/latest/download/AgentLink-Setup-1.0.2-x64.exe",
            "macos_intel": "",
            "macos_arm64": "",
            "linux_x64": "https://github.com/MrWoods1692/agentlink/releases/latest/download/agentlink-x86_64-unknown-linux-gnu",
            "linux_arm64": "https://github.com/MrWoods1692/agentlink/releases/latest/download/agentlink-aarch64-unknown-linux-gnu",
            "version": "v1.0.2",
            "mirrors": []
        })),
    ];
    for (k, v) in public_defaults {
        set_setting(pool, k, &v, false, true, None).await?;
    }
    let private_defaults: Vec<(&str, Value)> = vec![
        ("oauth_github", json!({
            "enabled": false,
            "client_id": "",
            "client_secret": "",
            "redirect_uri": "",
            "scope": "read:user user:email",
            "authorize_url": "https://github.com/login/oauth/authorize",
            "token_url": "https://github.com/login/oauth/access_token",
            "userinfo_url": "https://api.github.com/user"
        })),
        ("oauth_linuxdo", json!({
            "enabled": false,
            "client_id": "",
            "client_secret": "",
            "redirect_uri": "",
            "scope": "read",
            "authorize_url": "https://connect.linux.do/oauth2/authorize",
            "token_url": "https://connect.linux.do/oauth2/token",
            "userinfo_url": "https://connect.linux.do/api/user"
        })),
    ];
    for (k, v) in private_defaults {
        set_setting(pool, k, &v, false, false, None).await?;
    }
    Ok(())
}

fn default_pages() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("home", "hero", json!({
            "badge": "v1.0 · 全部功能免费 · 不限设备数量",
            "title": "让 AI Agent 安全触达每一台电脑",
            "subtitle": "跨平台、低占用、端到端加密的远程终端控制与分布式中继网络。四级智能路由自动择优，Shell 权限尽在掌控。",
            "primary_cta": "开始免费使用",
            "secondary_cta": "下载 Rust CLI",
            "stats": ["全站注册用户", "在线设备", "社区中继节点", "中继实时带宽"]
        })),
        ("home", "bento", json!({
            "title": "为 Agent 而生的远程控制基础设施",
            "subtitle": "从底层加密到可视化运维，每一处都克制而精准。",
            "items": [
                {"icon": "rust", "title": "Rust 超低占用", "desc": "常驻内存 < 25MB，空闲 CPU < 0.5%。单二进制静态分发，安装即用。", "accent": "cyan"},
                {"icon": "terminal", "title": "完整 Shell 控制", "desc": "同步 exec API 与交互式 PTY，Web Terminal 与本地终端体验一致。", "accent": "indigo"},
                {"icon": "lock", "title": "双向 ACL 锁", "desc": "为每台设备配置来源 Key 白名单，启用后强制客户端 Ed25519 签名验签。", "accent": "emerald"},
                {"icon": "log", "title": "本地加密日志", "desc": "Shell 与审计日志默认只存本机，平台按需经 E2EE 通道实时分页拉取。", "accent": "amber"},
                {"icon": "monitor", "title": "硬件监控大盘", "desc": "CPU / 内存 / 磁盘 / GPU 负载实时采集，设备画像与链路延迟一眼可读。", "accent": "sky"},
                {"icon": "globe", "title": "分布式中继生态", "desc": "公网节点自愿贡献带宽，区域稀缺系数与稳定性评分构建公平的贡献值体系。", "accent": "rose"}
            ]
        })),
        ("home", "routing", json!({
            "title": "四级智能路由，始终选择最优链路",
            "subtitle": "每次会话自动按优先级探测降级，全程端到端加密。",
            "steps": [
                {"key": "lan", "title": "局域网直连", "desc": "同子网 mDNS 探测，本地加密连接，毫秒级延迟、零公网流量。", "latency": "< 1 ms", "color": "#38BDF8"},
                {"key": "p2p", "title": "P2P 穿透", "desc": "STUN / ICE 交换反射地址，UDP 双向打洞直连。", "latency": "10–40 ms", "color": "#22D3EE"},
                {"key": "public", "title": "单方公网直连", "desc": "任意一方具备公网 IP 或 NAT 映射端口，由另一方主动建立加密连接。", "latency": "20–80 ms", "color": "#6366F1"},
                {"key": "relay", "title": "就近中继兜底", "desc": "自动选择最近且不拥挤的官方/社区中继，中继仅转发密文。", "latency": "40–150 ms", "color": "#F59E0B"}
            ]
        })),
        ("home", "pricing", json!({
            "title": "简单透明的定价",
            "price": "¥0",
            "price_note": "全部功能免费 · 不限设备数量 · 无隐藏套餐",
            "subtitle": "我们相信基础设施应当开放。AgentLink 对个人与团队完全免费。",
            "features": [
                "不限设备数量，添加任意多台电脑与 Agent",
                "完整官方 Agent API 与交互式 Web Terminal",
                "端到端加密全链路 + 双向 ACL 白名单锁",
                "定时硬件画像监控与本地日志按需拉取",
                "支持贡献社区中继并获得排行榜贡献值",
                "多邮箱绑定、GitHub / LinuxDo 快捷登录"
            ],
            "cta": "立即免费开始"
        })),
        ("home", "faq", json!({
            "title": "常见问题",
            "items": [
                {"q": "AgentLink 真的完全免费吗？", "a": "是的。所有功能——包括不限设备数量、Agent API、Web Terminal、E2EE 与中继贡献——全部免费，没有付费墙。"},
                {"q": "中继节点能看到我执行的命令吗？", "a": "不能。中继仅按会话 ID 转发端到端加密密文，只能看到密文长度与路由信息，无法解密任何命令或输出。"},
                {"q": "什么是 ACL 来源白名单？", "a": "为某台设备开启白名单后，只有被允许的、已部署 AgentLink 客户端的来源 Key 才能调用它；纯 HTTP Agent 将被拒绝，防止 Key 泄露后被滥用。"},
                {"q": "平台会保存我的 Shell 历史吗？", "a": "不会。Shell 执行日志默认只保存在你的本地设备，控制台查看时通过加密通道实时从本机拉取。"},
                {"q": "如何成为中继节点？", "a": "在 CLI 安装向导或本地管理面板中开启「中继贡献」即可；检测到公网环境后由你显式确认，还可自定义节点名称与带宽上限。"}
            ]
        })),
        ("home", "footer", json!({
            "copyright": "© 2026 AgentLink. All rights reserved.",
            "description": "面向 AI Agent 与开发者的端到端加密远程控制与分布式中继平台。",
            "links": [
                {"label": "下载 CLI", "href": "#/download"},
                {"label": "中继网络", "href": "#/relay"},
                {"label": "用户协议", "href": "#/legal/terms"},
                {"label": "隐私政策", "href": "#/legal/privacy"},
                {"label": "使用规范", "href": "#/legal/rules"}
            ]
        })),
        ("download", "download", json!({
            "title": "下载 AgentLink CLI",
            "subtitle": "单二进制跨平台客户端，内置本地可视化管理面板。",
            "steps": [
                "从控制台生成 Device Key 并妥善保存（仅完整展示一次）",
                "Windows 下载可视化安装器并跟随向导完成安装；其他平台下载对应二进制文件",
                "运行 agentlink setup，按向导完成 Key 绑定与网络配置",
                "运行 agentlink start 启动守护进程，浏览器访问本地面板 http://127.0.0.1:19800"
            ],
            "sha256_note": "所有发行版均提供 SHA256 校验值，也可在本地执行 agentlink update 校验签名后平滑更新。",
            "commands": [
                {"label": "安装向导", "cmd": "agentlink setup"},
                {"label": "启动服务", "cmd": "agentlink start"},
                {"label": "本地管理面板", "cmd": "agentlink panel --open"},
                {"label": "发起远程调用", "cmd": "agentlink exec --target <KEY> --cmd \"uname -a\""},
                {"label": "切换网络出口", "cmd": "agentlink net mode proxy"},
                {"label": "配置 NAT 公网入口", "cmd": "agentlink net public-endpoint set --host nat1.example.com --external-port 34567 --local-port 19900 --proto tcp"},
                {"label": "中继贡献限速", "cmd": "agentlink relay limit 10mbps"}
            ]
        })),
        ("relay", "intro", json!({
            "title": "社区中继网络",
            "subtitle": "公网节点自愿贡献闲置带宽，为全网提供就近加密转发。中继零知识、可限速、可自定义名称。",
            "rules": [
                {"title": "贡献值公式", "desc": "贡献值 = 有效转发字节 × 区域稀缺系数 × 在线稳定性系数"},
                {"title": "区域稀缺系数", "desc": "所在地区中继密度越低、需求越高，系数越高（1.0–2.0），鼓励分布式均衡覆盖。"},
                {"title": "在线稳定性系数", "desc": "基于连续在线时长与可用率动态计算（0.6–1.0），频繁掉线节点系数衰减。"},
                {"title": "防自刷机制", "desc": "同一账号下 Key 互传流量直接剔除；高频重复会话与低熵数据流触发风控降权；单对设备占比过高自动降权并写入审计。"}
            ]
        })),
        ("about", "intro", json!({
            "title": "连接每一台设备，也连接每一位构建者",
            "subtitle": "AgentLink 是面向 AI Agent 与开发者的开放远程控制基础设施。我们用克制的工具、端到端加密和社区协作，让跨设备工作更简单、更可靠。"
        })),
        ("about", "values", json!({
            "title": "我们相信，好的基础设施应当简单可靠",
            "items": [
                {"icon": "shield", "title": "安全从默认开始", "desc": "设备独立凭证、ACL 来源控制与端到端加密，让远程访问保持清晰的信任边界。"},
                {"icon": "terminal", "title": "专注开发者体验", "desc": "跨平台 Rust 客户端与直观的控制台，将复杂链路收进简单而熟悉的工具。"},
                {"icon": "globe", "title": "由社区共同连接", "desc": "每一个自愿贡献的中继节点，都为开放网络增加一条更可靠的连接。"}
            ]
        })),
        ("about", "story", json!({
            "title": "为 Agent 构建开放的基础设施",
            "description": "AgentLink 从一个朴素的想法出发：AI Agent 不应被限制在单一设备上。我们将远程终端、智能路由与分布式中继组合为轻量、免费、不限设备数量的服务，并以开源方式持续改进。"
        })),
        ("auth", "login", json!({
            "title": "欢迎回来",
            "subtitle": "登录 AgentLink 控制台，管理你的设备、Key 与中继节点。",
            "banned_template": "您的账号已被管理员封禁，如需申请解封，请联系管理员邮箱：{admin_email}"
        })),
        ("auth", "register", json!({
            "title": "申请 AgentLink 账号",
            "subtitle": "AgentLink 采用申请审批制：提交申请后由管理员审核，通过后即可登录使用。",
            "password_hint": "密码需 10–64 位，至少包含大写字母、小写字母、数字、特殊符号中的 3 类；禁止弱密码、连续字符、键盘序列以及包含邮箱前缀。"
        })),
        ("legal", "terms", json!({"title": "用户协议", "updated": "2026-12-01", "body_md": "# 用户协议\n\n欢迎使用 AgentLink。\n\n## 1. 服务说明\n\nAgentLink 提供面向 AI Agent 的远程终端控制与分布式中继服务。本平台全部功能免费，不限制设备数量。\n\n## 2. 账号与安全\n\n- 你应妥善保管 Device Key 与账号凭证。每个 Key 严格绑定一台设备。\n- 禁止利用本服务从事任何违反法律法规的活动。\n- 平台有权对违规账号执行封禁，并通过管理员邮箱提供申诉渠道。\n\n## 3. 中继贡献\n\n- 贡献中继带宽完全出于自愿，可随时在 CLI 中关闭。\n- 禁止通过自刷流量等方式操纵贡献值排行榜。\n\n## 4. 免责声明\n\n本服务按「现状」提供，不对因使用或无法使用本服务造成的损失承担责任。"})),
        ("legal", "privacy", json!({"title": "隐私政策", "updated": "2026-12-01", "body_md": "# 隐私政策\n\n我们高度重视你的隐私。\n\n## 1. 我们收集的信息\n\n- 账号信息：邮箱、昵称、加密后的密码哈希（Argon2id）。\n- 设备画像：主机名、系统版本、硬件规格与负载摘要。\n- 中继节点仅存储城市级脱敏坐标，绝不展示真实公网 IP 或精确地址。\n\n## 2. 我们不存储的内容\n\n- 你的 Shell 命令与输出仅保存在本地设备，平台不持久化全量 Shell 历史。\n- 中继节点仅转发密文，无法解密任何载荷。\n\n## 3. 数据安全\n\n- 全链路 TLS 传输，敏感配置使用 AES-256-GCM 加密存储。\n- 端到端加密采用 X25519 密钥交换 + ChaCha20-Poly1305。"})),
        ("legal", "rules", json!({"title": "使用规范", "updated": "2026-12-01", "body_md": "# 使用规范\n\n1. 不得利用 AgentLink 对未授权设备执行任何操作。\n2. 不得将 Device Key 泄露给不可信第三方；启用 ACL 白名单可进一步降低风险。\n3. 不得攻击、滥用官方或社区中继节点。\n4. 贡献中继节点时请合理设置带宽上限，避免影响自身网络。\n5. 违反上述规范可能导致账号被封禁，封禁后可联系管理员邮箱申请解封。"})),
    ]
}

/// Registration switched from instant sign-up to admin-approved applications. Refresh the
/// default register page copy in existing databases, but never override custom CMS edits.
async fn migrate_auth_register_copy_v106(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    if get_setting_value(pool, "auth_register_copy_v106").await.is_some() {
        return Ok(());
    }
    if let Some(row) = sqlx::query("SELECT id, content_json FROM page_configs WHERE page_slug = 'auth' AND section_key = 'register'")
        .fetch_optional(pool)
        .await?
    {
        let id: String = sqlx::Row::get(&row, "id");
        let raw: String = sqlx::Row::get(&row, "content_json");
        if let Ok(Value::Object(mut obj)) = serde_json::from_str::<Value>(&raw) {
            let title = obj.get("title").and_then(Value::as_str).unwrap_or("").to_string();
            let subtitle = obj.get("subtitle").and_then(Value::as_str).unwrap_or("").to_string();
            let mut changed = false;
            if title == "创建 AgentLink 账号" {
                obj.insert("title".into(), json!("申请 AgentLink 账号"));
                changed = true;
            }
            if subtitle.starts_with("注册即可免费使用全部功能") {
                obj.insert("subtitle".into(), json!("AgentLink 采用申请审批制：提交申请后由管理员审核，通过后即可登录使用。"));
                changed = true;
            }
            if changed {
                sqlx::query("UPDATE page_configs SET content_json = ?, updated_at = ? WHERE id = ?")
                    .bind(Value::Object(obj).to_string())
                    .bind(now())
                    .bind(&id)
                    .execute(pool)
                    .await?;
            }
        }
    }
    set_setting(pool, "auth_register_copy_v106", &json!(true), false, false, None).await?;
    Ok(())
}

async fn seed_pages(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    if !table_empty(pool, "page_configs").await {
        return Ok(());
    }
    for (slug, section, content) in default_pages() {
        sqlx::query(
            "INSERT INTO page_configs (id, page_slug, section_key, content_json, updated_by, updated_at)
             VALUES (?, ?, ?, ?, NULL, ?)",
        )
        .bind(new_id("pg"))
        .bind(slug)
        .bind(section)
        .bind(content.to_string())
        .bind(now())
        .execute(pool)
        .await?;
    }
    Ok(())
}

async fn seed_about_page(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    for (slug, section, content) in default_pages().into_iter().filter(|(slug, _, _)| *slug == "about") {
        sqlx::query(
            "INSERT OR IGNORE INTO page_configs (id, page_slug, section_key, content_json, updated_by, updated_at)
             VALUES (?, ?, ?, ?, NULL, ?)",
        )
        .bind(format!("page_{slug}_{section}"))
        .bind(slug)
        .bind(section)
        .bind(content.to_string())
        .bind(crate::util::now())
        .execute(pool)
        .await?;
    }
    Ok(())
}
