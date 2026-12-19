use argon2::password_hash::{rand_core::OsRng as PwOsRng, PasswordHasher, SaltString};
use argon2::Argon2;
use serde_json::{json, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::str::FromStr;

use crate::util::{new_id, now, set_setting, DEFAULT_EMAIL_WHITELIST};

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
    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS page_config_history (
            id TEXT PRIMARY KEY,
            page_slug TEXT NOT NULL,
            version INTEGER NOT NULL,
            sections_json TEXT NOT NULL,
            published_by TEXT,
            published_at TEXT NOT NULL
        );",
    )
    .execute(&pool)
    .await?;
    Ok(pool)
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
    seed_user_types(pool).await?;
    seed_settings(pool).await?;
    seed_pages(pool).await?;
    seed_users_and_relays(pool).await?;
    seed_announcements(pool).await?;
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
        ("admin_contact_email", json!("admin@agentlink.dev")),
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
            "macos_intel": "https://github.com/MrWoods1692/agentlink/releases/latest/download/agentlink-x86_64-apple-darwin",
            "macos_arm64": "https://github.com/MrWoods1692/agentlink/releases/latest/download/agentlink-aarch64-apple-darwin",
            "linux_x64": "https://github.com/MrWoods1692/agentlink/releases/latest/download/agentlink-x86_64-unknown-linux-gnu",
            "linux_arm64": "https://github.com/MrWoods1692/agentlink/releases/latest/download/agentlink-aarch64-unknown-linux-gnu",
            "version": "v1.0.0"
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
        ("smtp", json!({
            "enabled": false,
            "host": "smtp.qq.com",
            "port": 465,
            "encryption": "ssl",
            "username": "",
            "auth_code": "",
            "from_name": "AgentLink 系统通知",
            "reply_to": ""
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
                "下载并解压对应平台的 agentlink 可执行文件",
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
        ("auth", "login", json!({
            "title": "欢迎回来",
            "subtitle": "登录 AgentLink 控制台，管理你的设备、Key 与中继节点。",
            "banned_template": "您的账号已被管理员封禁，如需申请解封，请联系管理员邮箱：{admin_email}"
        })),
        ("auth", "register", json!({
            "title": "创建 AgentLink 账号",
            "subtitle": "注册即可免费使用全部功能，不限设备数量。",
            "password_hint": "密码需 10–64 位，至少包含大写字母、小写字母、数字、特殊符号中的 3 类；禁止弱密码、连续字符、键盘序列以及包含邮箱前缀。"
        })),
        ("legal", "terms", json!({"title": "用户协议", "updated": "2026-12-01", "body_md": "# 用户协议\n\n欢迎使用 AgentLink。\n\n## 1. 服务说明\n\nAgentLink 提供面向 AI Agent 的远程终端控制与分布式中继服务。本平台全部功能免费，不限制设备数量。\n\n## 2. 账号与安全\n\n- 你应妥善保管 Device Key 与账号凭证。每个 Key 严格绑定一台设备。\n- 禁止利用本服务从事任何违反法律法规的活动。\n- 平台有权对违规账号执行封禁，并通过管理员邮箱提供申诉渠道。\n\n## 3. 中继贡献\n\n- 贡献中继带宽完全出于自愿，可随时在 CLI 中关闭。\n- 禁止通过自刷流量等方式操纵贡献值排行榜。\n\n## 4. 免责声明\n\n本服务按「现状」提供，不对因使用或无法使用本服务造成的损失承担责任。"})),
        ("legal", "privacy", json!({"title": "隐私政策", "updated": "2026-12-01", "body_md": "# 隐私政策\n\n我们高度重视你的隐私。\n\n## 1. 我们收集的信息\n\n- 账号信息：邮箱、昵称、加密后的密码哈希（Argon2id）。\n- 设备画像：主机名、系统版本、硬件规格与负载摘要。\n- 中继节点仅存储城市级脱敏坐标，绝不展示真实公网 IP 或精确地址。\n\n## 2. 我们不存储的内容\n\n- 你的 Shell 命令与输出仅保存在本地设备，平台不持久化全量 Shell 历史。\n- 中继节点仅转发密文，无法解密任何载荷。\n\n## 3. 数据安全\n\n- 全链路 TLS 传输，敏感配置使用 AES-256-GCM 加密存储。\n- 端到端加密采用 X25519 密钥交换 + ChaCha20-Poly1305。"})),
        ("legal", "rules", json!({"title": "使用规范", "updated": "2026-12-01", "body_md": "# 使用规范\n\n1. 不得利用 AgentLink 对未授权设备执行任何操作。\n2. 不得将 Device Key 泄露给不可信第三方；启用 ACL 白名单可进一步降低风险。\n3. 不得攻击、滥用官方或社区中继节点。\n4. 贡献中继节点时请合理设置带宽上限，避免影响自身网络。\n5. 违反上述规范可能导致账号被封禁，封禁后可联系管理员邮箱申请解封。"})),
    ]
}

async fn seed_pages(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    if !table_empty(pool, "page_configs").await {
        repair_empty_page_history(pool).await?;
        return Ok(());
    }
    let mut by_slug: std::collections::HashMap<String, serde_json::Map<String, Value>> = std::collections::HashMap::new();
    for (slug, section, content) in default_pages() {
        sqlx::query(
            "INSERT INTO page_configs (id, page_slug, section_key, content_json, version, status, updated_by, updated_at)
             VALUES (?, ?, ?, ?, 1, 'published', NULL, ?)",
        )
        .bind(new_id("pg"))
        .bind(slug)
        .bind(section)
        .bind(content.to_string())
        .bind(now())
        .execute(pool)
        .await?;
        by_slug
            .entry(slug.to_string())
            .or_default()
            .insert(section.to_string(), content);
    }
    for (slug, sections) in by_slug {
        let sections_json = Value::Object(sections).to_string();
        sqlx::query(
            "INSERT INTO page_config_history (id, page_slug, version, sections_json, published_by, published_at)
             VALUES (?, ?, 1, ?, NULL, ?)",
        )
        .bind(new_id("pgh"))
        .bind(&slug)
        .bind(&sections_json)
        .bind(now())
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Repair legacy seed rows whose page_config_history snapshot was empty, so rollback to v1 works.
async fn repair_empty_page_history(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    let slugs: Vec<String> = sqlx::query_scalar("SELECT DISTINCT page_slug FROM page_configs WHERE status = 'published'")
        .fetch_all(pool)
        .await
        .unwrap_or_default();
    for slug in slugs {
        let non_empty: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM page_config_history WHERE page_slug = ? AND sections_json <> '{}' AND sections_json <> ''",
        )
        .bind(&slug)
        .fetch_one(pool)
        .await
        .unwrap_or(0);
        if non_empty > 0 {
            continue;
        }
        let rows = sqlx::query("SELECT section_key, content_json FROM page_configs WHERE page_slug = ? AND status = 'published'")
            .bind(&slug)
            .fetch_all(pool)
            .await
            .unwrap_or_default();
        let mut sections = serde_json::Map::new();
        for r in rows {
            let key: String = r.get("section_key");
            let content: Value = serde_json::from_str(&r.get::<String, _>("content_json")).unwrap_or(Value::Null);
            sections.insert(key, content);
        }
        if sections.is_empty() {
            continue;
        }
        let json = Value::Object(sections).to_string();
        let updated = sqlx::query(
            "UPDATE page_config_history SET sections_json = ? WHERE page_slug = ? AND version = 1",
        )
        .bind(&json)
        .bind(&slug)
        .execute(pool)
        .await?;
        if updated.rows_affected() == 0 {
            sqlx::query(
                "INSERT INTO page_config_history (id, page_slug, version, sections_json, published_by, published_at) VALUES (?, ?, 1, ?, NULL, ?)",
            )
            .bind(new_id("pgh"))
            .bind(&slug)
            .bind(&json)
            .bind(now())
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}

async fn seed_announcements(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    if !table_empty(pool, "announcements").await {
        return Ok(());
    }
    let items = vec![
        (
            "AgentLink v1.0 正式发布：全部功能免费",
            "欢迎使用 **AgentLink**！\n\n- 全站功能 **100% 免费**，不限制设备数量\n- 四级智能路由：局域网直连 → P2P 穿透 → 单方公网 → 就近 E2EE 中继\n- 双向 ACL 白名单锁、本地优先日志、交互式 Web Terminal\n- 公网节点可自愿贡献中继带宽，参与贡献值排行榜\n\n下载 CLI 后运行 `agentlink setup` 即可完成初始化。",
            "release",
            "important",
            json!(["banner", "console"]).to_string(),
            "published",
            1,
        ),
        (
            "中继节点地图与贡献排行榜上线",
            "官网「中继网络」页面现已支持暗黑交互式地图：\n\n- 官方节点与社区节点区分标识\n- 实时拥挤度着色（空闲 / 适中 / 拥挤）\n- 城市级脱敏坐标与点聚合展示\n- 按区域、类型、空闲状态筛选\n\n在本地管理面板或 CLI 中开启中继贡献，即可出现在地图上。",
            "relay",
            "info",
            json!(["console"]).to_string(),
            "published",
            0,
        ),
        (
            "安全提醒：请妥善保管 Device Key",
            "每个 Device Key 仅完整展示一次，且严格 1:1 绑定一台设备。\n\n- 请勿将 Key 提交到公开仓库或发送给不可信第三方\n- 对高敏感设备，请开启「访问控制（ACL）」白名单模式\n- 如怀疑 Key 泄露，请立即在控制台重置 Key 或解绑设备",
            "security",
            "info",
            json!(["console"]).to_string(),
            "published",
            0,
        ),
    ];
    for (title, content, cat, level, placements, status, pinned) in items {
        sqlx::query(
            "INSERT INTO announcements (id, title, content_md, category, level, placements_json, target_scope, is_pinned, publish_at, expire_at, status, created_by, created_at)
             VALUES (?, ?, ?, ?, ?, ?, 'all', ?, ?, NULL, ?, NULL, ?)",
        )
        .bind(new_id("ann"))
        .bind(title)
        .bind(content)
        .bind(cat)
        .bind(level)
        .bind(placements)
        .bind(pinned)
        .bind(now())
        .bind(status)
        .bind(now())
        .execute(pool)
        .await?;
    }
    Ok(())
}

async fn seed_users_and_relays(pool: &SqlitePool) -> Result<(), Box<dyn std::error::Error>> {
    if !table_empty(pool, "users").await {
        return Ok(());
    }
    let admin_type_id: i64 = sqlx::query_scalar("SELECT id FROM user_types WHERE code = 'admin'")
        .fetch_one(pool)
        .await?;
    let free_type_id: i64 = sqlx::query_scalar("SELECT id FROM user_types WHERE code = 'free'")
        .fetch_one(pool)
        .await?;

    // Super admin
    let admin_id = new_id("usr");
    sqlx::query(
        "INSERT INTO users (id, primary_email, password_hash, nickname, bio, role, user_type_id, status, created_at)
         VALUES (?, ?, ?, ?, ?, 'superadmin', ?, 'active', ?)",
    )
    .bind(&admin_id)
    .bind("admin@agentlink.dev")
    .bind(hash_password("Admin@AgentLink2026!"))
    .bind("root")
    .bind("AgentLink 平台超级管理员")
    .bind(admin_type_id)
    .bind(now())
    .execute(pool)
    .await?;
    sqlx::query(
        "INSERT INTO user_emails (id, user_id, email, is_primary, verified_at, created_at) VALUES (?, ?, ?, 1, ?, ?)",
    )
    .bind(new_id("em"))
    .bind(&admin_id)
    .bind("admin@agentlink.dev")
    .bind(now())
    .bind(now())
    .execute(pool)
    .await?;

    // Demo community contributors for the leaderboard / relay map
    let demo_users: Vec<(&str, &str, &str, bool)> = vec![
        ("lin@proton.me", "Lin", "分布式网络爱好者，成都节点维护者。", false),
        ("mira@outlook.com", "Mira", "边缘计算 / 独立开发者。", false),
        ("chen@163.com", "陈屿", "武汉光谷，热爱开源基础设施。", false),
        ("sora@gmail.com", "Sora", "喜欢折腾软路由与家庭机房。", true),
        ("nord@protonmail.com", "Nord", "Relay contributor across APAC & NA.", false),
        ("ana@icloud.com", "Ana", "LatAm community relay volunteer.", false),
    ];
    let mut demo_ids = Vec::new();
    for (email, nick, bio, hide) in &demo_users {
        let id = new_id("usr");
        sqlx::query(
            "INSERT INTO users (id, primary_email, password_hash, nickname, bio, hide_on_leaderboard, role, user_type_id, status, created_at)
             VALUES (?, ?, ?, ?, ?, ?, 'user', ?, 'active', ?)",
        )
        .bind(&id)
        .bind(email)
        .bind(hash_password(&crate::util::random_token(24)))
        .bind(nick)
        .bind(bio)
        .bind(if *hide { 1 } else { 0 })
        .bind(free_type_id)
        .bind(now())
        .execute(pool)
        .await?;
        sqlx::query(
            "INSERT INTO user_emails (id, user_id, email, is_primary, verified_at, created_at) VALUES (?, ?, ?, 1, ?, ?)",
        )
        .bind(new_id("em"))
        .bind(&id)
        .bind(email)
        .bind(now())
        .bind(now())
        .execute(pool)
        .await?;
        demo_ids.push(id);
    }

    // Official relay nodes
    let official = vec![
        ("AgentLink 华北核心 · 北京", "China", "Beijing", 39.9042, 116.4074, 1000.0, 24, 0),
        ("AgentLink 华东核心 · 上海", "China", "Shanghai", 31.2304, 121.4737, 1000.0, 46, 1),
        ("AgentLink 华南核心 · 广州", "China", "Guangzhou", 23.1291, 113.2644, 1000.0, 31, 0),
        ("AgentLink 西南核心 · 成都", "China", "Chengdu", 30.5728, 104.0668, 1000.0, 52, 2),
        ("AgentLink 香港边缘", "China", "Hong Kong", 22.3193, 114.1694, 800.0, 38, 0),
        ("AgentLink 东京边缘", "Japan", "Tokyo", 35.6762, 139.6503, 800.0, 61, 1),
        ("AgentLink 新加坡边缘", "Singapore", "Singapore", 1.3521, 103.8198, 800.0, 44, 0),
        ("AgentLink 法兰克福边缘", "Germany", "Frankfurt", 50.1109, 8.6821, 800.0, 27, 0),
        ("AgentLink 美东边缘", "United States", "Ashburn", 39.0438, -77.4874, 800.0, 55, 2),
        ("AgentLink 悉尼边缘", "Australia", "Sydney", -33.8688, 151.2093, 600.0, 33, 0),
        ("AgentLink 伦敦边缘", "United Kingdom", "London", 51.5074, -0.1278, 600.0, 48, 1),
        ("AgentLink 圣保罗边缘", "Brazil", "Sao Paulo", -23.5505, -46.6333, 600.0, 19, 0),
    ];
    for (name, country, city, lat, lng, bw, cong, _) in official {
        let stable = 86400 * 21 + rand::random::<u32>() as i64 % 86400 * 10;
        sqlx::query(
            "INSERT INTO relay_nodes (id, device_id, user_id, node_name, is_official, region_country, region_city, geo_lat, geo_lng, bandwidth_limit_mbps, measured_mbps, congestion_level, region_scarcity_factor, stability_factor, stable_online_seconds, total_bytes_forwarded, last_heartbeat_at, status, created_at)
             VALUES (?, NULL, NULL, ?, 1, ?, ?, ?, ?, ?, ?, ?, 1.0, 1.0, ?, ?, ?, 'online', ?)",
        )
        .bind(new_id("rel"))
        .bind(name)
        .bind(country)
        .bind(city)
        .bind(lat)
        .bind(lng)
        .bind(bw)
        .bind(bw * cong as f64 / 100.0)
        .bind(cong)
        .bind(stable)
        .bind((stable as f64 * 0.8) as i64)
        .bind(now())
        .bind(now())
        .execute(pool)
        .await?;
    }

    // Community relay nodes
    let community = vec![
        (0usize, "西南极客节点", "China", "Chengdu", 30.5728, 104.0668, 100.0, 22, 0.0),
        (1usize, "江城节点", "China", "Wuhan", 30.5928, 114.3055, 50.0, 58, 0.0),
        (2usize, "长安节点", "China", "Xi'an", 34.3416, 108.9398, 80.0, 35, 0.0),
        (3usize, "彩云节点", "China", "Kunming", 25.0389, 102.7183, 30.0, 12, 0.0),
        (4usize, "Maple Relay", "Canada", "Vancouver", 49.2827, -123.1207, 100.0, 30, 0.0),
        (4usize, "Southern Cross", "Australia", "Sydney", -33.8688, 151.2093, 50.0, 66, 0.0),
        (5usize, "Andes Relay", "Brazil", "Sao Paulo", -23.5505, -46.6333, 60.0, 25, 0.0),
        (4usize, "Kansai Relay", "Japan", "Osaka", 34.6937, 135.5023, 80.0, 40, 0.0),
        (2usize, "Harbin Edge", "China", "Harbin", 45.8038, 126.5349, 40.0, 18, 0.0),
    ];
    let mut rel_ids = Vec::new();
    for (uid_idx, name, country, city, lat, lng, bw, cong, _) in community {
        let id = new_id("rel");
        let stable = 3600 * 30 + rand::random::<u32>() as i64 % (3600 * 40);
        let measured = bw * cong as f64 / 100.0;
        sqlx::query(
            "INSERT INTO relay_nodes (id, device_id, user_id, node_name, is_official, region_country, region_city, geo_lat, geo_lng, bandwidth_limit_mbps, measured_mbps, congestion_level, region_scarcity_factor, stability_factor, stable_online_seconds, total_bytes_forwarded, last_heartbeat_at, status, created_at)
             VALUES (?, NULL, ?, ?, 0, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'online', ?)",
        )
        .bind(&id)
        .bind(&demo_ids[uid_idx])
        .bind(name)
        .bind(country)
        .bind(city)
        .bind(lat)
        .bind(lng)
        .bind(bw)
        .bind(measured)
        .bind(cong)
        .bind(1.4_f64)
        .bind(0.9_f64)
        .bind(stable)
        .bind((stable as f64 * measured * 3.0) as i64)
        .bind(now())
        .bind(now())
        .execute(pool)
        .await?;
        rel_ids.push(id);
    }

    // Historical traffic for leaderboard (last 20 days)
    for (idx, rel_id) in rel_ids.iter().enumerate() {
        for d in 0..20 {
            let day = (chrono::Utc::now() - chrono::Duration::days(d)).format("%Y-%m-%d").to_string();
            let seed = ((idx * 7919 + d as usize * 104729) % 1000) as f64 / 1000.0;
            let base = 2.0 + seed * 9.0; // GB per day
            let raw = (base * 1_000_000_000.0 * 1.12) as i64;
            let self_ex = (base * 1_000_000_000.0 * 0.07) as i64;
            let valid = raw - self_ex;
            let scarcity = 1.2 + ((idx % 4) as f64) * 0.15;
            let stability = 0.85 + ((idx % 3) as f64) * 0.04;
            let score = valid as f64 * scarcity * stability;
            sqlx::query(
                "INSERT OR REPLACE INTO relay_traffic_daily (id, relay_node_id, stat_date, raw_bytes_forwarded, valid_bytes_forwarded, self_transfer_excluded_bytes, region_scarcity_factor, stability_factor, contribution_score, risk_adjusted)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
            )
            .bind(format!("rtd_{}_{}", rel_id, day))
            .bind(rel_id)
            .bind(&day)
            .bind(raw)
            .bind(valid)
            .bind(self_ex)
            .bind(scarcity)
            .bind(stability)
            .bind(score)
            .execute(pool)
            .await?;
        }
    }
    Ok(())
}
