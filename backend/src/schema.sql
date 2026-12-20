PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS user_types (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    code TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    api_rpm INTEGER NOT NULL DEFAULT 0,
    max_exec_timeout_sec INTEGER NOT NULL DEFAULT 60,
    allow_relay INTEGER NOT NULL DEFAULT 1,
    is_admin_unlimited INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS users (
    id TEXT PRIMARY KEY,
    username TEXT UNIQUE,
    primary_email TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    nickname TEXT NOT NULL,
    bio TEXT NOT NULL DEFAULT '',
    avatar_url TEXT NOT NULL DEFAULT '',
    hide_on_leaderboard INTEGER NOT NULL DEFAULT 0,
    role TEXT NOT NULL DEFAULT 'user',
    user_type_id INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL DEFAULT 'active',
    ban_reason TEXT,
    banned_until TEXT,
    banned_by TEXT,
    banned_at TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS user_emails (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    email TEXT NOT NULL UNIQUE,
    is_primary INTEGER NOT NULL DEFAULT 0,
    verified_at TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS user_oauth_accounts (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider TEXT NOT NULL,
    provider_user_id TEXT NOT NULL,
    provider_username TEXT,
    provider_avatar TEXT,
    bound_at TEXT NOT NULL,
    UNIQUE(provider, provider_user_id)
);

CREATE TABLE IF NOT EXISTS site_settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    is_encrypted INTEGER NOT NULL DEFAULT 0,
    is_public INTEGER NOT NULL DEFAULT 0,
    updated_by TEXT,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS page_configs (
    id TEXT PRIMARY KEY,
    page_slug TEXT NOT NULL,
    section_key TEXT NOT NULL,
    content_json TEXT NOT NULL,
    updated_by TEXT,
    updated_at TEXT NOT NULL,
    UNIQUE(page_slug, section_key)
);

CREATE TABLE IF NOT EXISTS announcements (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    content_md TEXT NOT NULL,
    category TEXT NOT NULL DEFAULT 'system',
    level TEXT NOT NULL DEFAULT 'info',
    placements_json TEXT NOT NULL DEFAULT '["banner","console"]',
    target_scope TEXT NOT NULL DEFAULT 'all',
    target_user_type_id INTEGER,
    is_pinned INTEGER NOT NULL DEFAULT 0,
    publish_at TEXT,
    expire_at TEXT,
    status TEXT NOT NULL DEFAULT 'draft',
    created_by TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS announcement_reads (
    announcement_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    read_at TEXT NOT NULL,
    PRIMARY KEY (announcement_id, user_id)
);

CREATE TABLE IF NOT EXISTS device_keys (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    key_hash TEXT NOT NULL UNIQUE,
    key_prefix TEXT NOT NULL,
    key_last4 TEXT NOT NULL,
    remark TEXT NOT NULL DEFAULT '',
    acl_mode TEXT NOT NULL DEFAULT 'allow_all',
    status TEXT NOT NULL DEFAULT 'unbound',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS devices (
    id TEXT PRIMARY KEY,
    key_id TEXT NOT NULL UNIQUE REFERENCES device_keys(id) ON DELETE CASCADE,
    machine_fingerprint TEXT NOT NULL,
    device_pubkey TEXT NOT NULL,
    box_pubkey TEXT NOT NULL DEFAULT '',
    hostname TEXT NOT NULL DEFAULT '',
    device_type TEXT NOT NULL DEFAULT 'desktop',
    os_info TEXT NOT NULL DEFAULT '',
    hw_spec_json TEXT NOT NULL DEFAULT '{}',
    metrics_json TEXT NOT NULL DEFAULT '{}',
    metrics_at TEXT,
    is_online INTEGER NOT NULL DEFAULT 0,
    last_seen_at TEXT,
    nat_type TEXT NOT NULL DEFAULT 'unknown',
    lan_ips TEXT NOT NULL DEFAULT '[]',
    public_ip TEXT NOT NULL DEFAULT '',
    custom_public_host TEXT NOT NULL DEFAULT '',
    custom_public_port INTEGER,
    local_listen_port INTEGER,
    public_endpoint_verified INTEGER NOT NULL DEFAULT 0,
    current_route TEXT NOT NULL DEFAULT 'none',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS key_acl_rules (
    id TEXT PRIMARY KEY,
    target_key_id TEXT NOT NULL REFERENCES device_keys(id) ON DELETE CASCADE,
    allowed_caller_key_id TEXT NOT NULL REFERENCES device_keys(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL,
    UNIQUE(target_key_id, allowed_caller_key_id)
);

CREATE TABLE IF NOT EXISTS relay_nodes (
    id TEXT PRIMARY KEY,
    device_id TEXT UNIQUE REFERENCES devices(id) ON DELETE SET NULL,
    user_id TEXT,
    node_name TEXT NOT NULL,
    is_official INTEGER NOT NULL DEFAULT 0,
    region_country TEXT NOT NULL DEFAULT '',
    region_city TEXT NOT NULL DEFAULT '',
    geo_lat REAL NOT NULL DEFAULT 0,
    geo_lng REAL NOT NULL DEFAULT 0,
    bandwidth_limit_mbps REAL NOT NULL DEFAULT 0,
    measured_mbps REAL NOT NULL DEFAULT 0,
    congestion_level INTEGER NOT NULL DEFAULT 0,
    region_scarcity_factor REAL NOT NULL DEFAULT 1.0,
    stability_factor REAL NOT NULL DEFAULT 1.0,
    stable_online_seconds INTEGER NOT NULL DEFAULT 0,
    total_bytes_forwarded INTEGER NOT NULL DEFAULT 0,
    last_offline_at TEXT,
    last_heartbeat_at TEXT,
    status TEXT NOT NULL DEFAULT 'online',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS relay_traffic_daily (
    id TEXT PRIMARY KEY,
    relay_node_id TEXT NOT NULL REFERENCES relay_nodes(id) ON DELETE CASCADE,
    stat_date TEXT NOT NULL,
    raw_bytes_forwarded INTEGER NOT NULL DEFAULT 0,
    valid_bytes_forwarded INTEGER NOT NULL DEFAULT 0,
    self_transfer_excluded_bytes INTEGER NOT NULL DEFAULT 0,
    region_scarcity_factor REAL NOT NULL DEFAULT 1.0,
    stability_factor REAL NOT NULL DEFAULT 1.0,
    contribution_score REAL NOT NULL DEFAULT 0,
    risk_adjusted INTEGER NOT NULL DEFAULT 0,
    UNIQUE(relay_node_id, stat_date)
);

CREATE TABLE IF NOT EXISTS audit_logs (
    id TEXT PRIMARY KEY,
    actor_user_id TEXT,
    action TEXT NOT NULL,
    target_type TEXT,
    target_id TEXT,
    ip TEXT,
    detail_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);

-- 注册审批：访客提交注册申请，管理员审核通过后才创建正式账号。
CREATE TABLE IF NOT EXISTS registration_requests (
    id TEXT PRIMARY KEY,
    email TEXT NOT NULL,
    nickname TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'pending',
    review_note TEXT,
    reviewed_by TEXT,
    reviewed_at TEXT,
    ip TEXT,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    csrf_token TEXT NOT NULL,
    expires_at TEXT NOT NULL,
    ip TEXT,
    user_agent TEXT,
    revoked INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS captcha_challenges (
    nonce TEXT PRIMARY KEY,
    action TEXT NOT NULL,
    width REAL NOT NULL DEFAULT 320,
    ip TEXT,
    expires_at TEXT NOT NULL,
    used INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS captcha_tokens (
    token_hash TEXT PRIMARY KEY,
    action TEXT NOT NULL,
    ip TEXT,
    expires_at TEXT NOT NULL,
    used INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS oauth_states (
    state TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    user_id TEXT,
    expires_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS login_failures (
    email TEXT NOT NULL,
    ip TEXT NOT NULL,
    failed_count INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (email, ip)
);

CREATE INDEX IF NOT EXISTS idx_keys_user ON device_keys(user_id);
CREATE INDEX IF NOT EXISTS idx_devices_key ON devices(key_id);
CREATE INDEX IF NOT EXISTS idx_acl_target ON key_acl_rules(target_key_id);
CREATE INDEX IF NOT EXISTS idx_relay_user ON relay_nodes(user_id);
CREATE INDEX IF NOT EXISTS idx_traffic_node_date ON relay_traffic_daily(relay_node_id, stat_date);
CREATE INDEX IF NOT EXISTS idx_audit_created ON audit_logs(created_at);
CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id);
CREATE INDEX IF NOT EXISTS idx_announcements_status ON announcements(status, publish_at, expire_at);
CREATE INDEX IF NOT EXISTS idx_registration_requests_status ON registration_requests(status, created_at);
CREATE UNIQUE INDEX IF NOT EXISTS idx_registration_requests_pending_email
    ON registration_requests(email) WHERE status = 'pending';
