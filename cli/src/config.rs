use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub server_url: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub machine_fingerprint: String,
    #[serde(default)]
    pub ed25519_secret: String,
    #[serde(default)]
    pub x25519_secret: String,
    #[serde(default)]
    pub autostart: bool,
    #[serde(default = "default_auto_update")]
    pub auto_update: bool,
    #[serde(default)]
    pub relay_enabled: bool,
    #[serde(default)]
    pub relay_limit_mbps: f64,
    #[serde(default)]
    pub relay_node_name: String,
    #[serde(default = "default_relay_port")]
    pub relay_port: u16,
    #[serde(default = "default_panel_port")]
    pub panel_port: u16,
    #[serde(default)]
    pub local_panel_token: String,
    #[serde(default = "default_net_mode")]
    pub net_mode: String,
    #[serde(default)]
    pub proxy_url: String,
    #[serde(default)]
    pub bind_interface: String,
    #[serde(default)]
    pub custom_public_host: String,
    #[serde(default)]
    pub custom_public_port: u16,
    #[serde(default)]
    pub custom_local_port: u16,
    #[serde(default = "default_proto")]
    pub custom_proto: String,
    #[serde(default)]
    pub public_endpoint_verified: bool,
    #[serde(default = "default_retention")]
    pub log_retention_days: i64,
    #[serde(default = "default_log_max_mb")]
    pub log_max_mb: u64,
}

fn default_relay_port() -> u16 {
    19900
}
fn default_auto_update() -> bool {
    true
}
fn default_panel_port() -> u16 {
    19800
}
fn default_net_mode() -> String {
    "direct".to_string()
}
fn default_proto() -> String {
    "tcp".to_string()
}
fn default_retention() -> i64 {
    14
}
fn default_log_max_mb() -> u64 {
    100
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server_url: "http://127.0.0.1:8080".to_string(),
            key: String::new(),
            device_id: String::new(),
            machine_fingerprint: String::new(),
            ed25519_secret: String::new(),
            x25519_secret: String::new(),
            autostart: true,
            auto_update: true,
            relay_enabled: false,
            relay_limit_mbps: 0.0,
            relay_node_name: String::new(),
            relay_port: default_relay_port(),
            panel_port: default_panel_port(),
            local_panel_token: random_hex(24),
            net_mode: default_net_mode(),
            proxy_url: String::new(),
            bind_interface: String::new(),
            custom_public_host: String::new(),
            custom_public_port: 0,
            custom_local_port: 0,
            custom_proto: default_proto(),
            public_endpoint_verified: false,
            log_retention_days: default_retention(),
            log_max_mb: default_log_max_mb(),
        }
    }
}

pub fn random_hex(nbytes: usize) -> String {
    let mut b = vec![0u8; nbytes];
    rand::thread_rng().fill_bytes(&mut b);
    hex::encode(b)
}

pub fn b64e(data: &[u8]) -> String {
    STANDARD.encode(data)
}

pub fn b64d(s: &str) -> Option<Vec<u8>> {
    STANDARD.decode(s).ok()
}

pub fn home_dir() -> PathBuf {
    if let Ok(h) = std::env::var("AGENTLINK_HOME") {
        return PathBuf::from(h);
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("agentlink")
}

pub fn config_path() -> PathBuf {
    home_dir().join("config.toml")
}

pub fn logs_dir() -> PathBuf {
    home_dir().join("logs")
}

pub fn pid_path() -> PathBuf {
    home_dir().join("agentlink.pid")
}

/// Exclusive lock held by the running daemon for its whole lifetime.
pub fn lock_path() -> PathBuf {
    home_dir().join("agentlink.lock")
}

pub fn ensure_home() -> std::io::Result<()> {
    std::fs::create_dir_all(home_dir())?;
    std::fs::create_dir_all(logs_dir())?;
    Ok(())
}

pub fn load_config() -> Config {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(s) => match toml::from_str::<Config>(&s) {
            Ok(mut cfg) => {
                if cfg.local_panel_token.is_empty() {
                    cfg.local_panel_token = random_hex(24);
                }
                cfg.net_mode = "direct".to_string();
                cfg.proxy_url.clear();
                cfg.bind_interface.clear();
                cfg
            }
            Err(e) => {
                eprintln!("配置文件解析失败，将使用默认配置: {}", e);
                Config::default()
            }
        },
        Err(_) => Config::default(),
    }
}

pub fn save_config(cfg: &Config) -> Result<(), String> {
    ensure_home().map_err(|e| e.to_string())?;
    let text = toml::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    let path = config_path();
    let temp = path.with_extension("toml.tmp");
    std::fs::write(&temp, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(windows)]
    if path.exists() {
        let backup = path.with_extension("toml.bak");
        if backup.exists() {
            std::fs::remove_file(&backup).map_err(|e| format!("清理旧配置备份失败: {}", e))?;
        }
        std::fs::rename(&path, &backup).map_err(|e| format!("备份原配置失败: {}", e))?;
        if let Err(e) = std::fs::rename(&temp, &path) {
            let _ = std::fs::rename(&backup, &path);
            return Err(format!("保存配置失败，原配置已恢复: {}", e));
        }
        let _ = std::fs::remove_file(backup);
        return Ok(());
    }
    std::fs::rename(&temp, &path).map_err(|e| format!("保存配置失败: {}", e))?;
    Ok(())
}

pub fn mask_key(key: &str) -> String {
    if key.chars().count() <= 12 {
        return "••••".to_string();
    }
    let prefix: String = key.chars().take(12).collect();
    let suffix: String = key.chars().rev().take(4).collect::<String>().chars().rev().collect();
    format!("{}••••{}", prefix, suffix)
}

#[cfg(test)]
mod tests {
    use super::mask_key;

    #[test]
    fn masks_unicode_without_splitting_characters() {
        assert_eq!(mask_key("al_live_测试设备密钥安全"), "al_live_测试设备••••密钥安全");
        assert_eq!(mask_key("短Key"), "••••");
    }
}

pub fn server_http_base(cfg: &Config) -> String {
    cfg.server_url.trim_end_matches('/').to_string()
}

pub fn server_ws_base(cfg: &Config) -> String {
    let base = server_http_base(cfg);
    if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{}", rest)
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{}", rest)
    } else {
        format!("ws://{}", base)
    }
}
