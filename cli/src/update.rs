use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

use crate::config::Config;

#[derive(Debug, Clone)]
pub struct Release {
    pub current: String,
    pub latest: String,
    pub download_url: String,
    pub available: bool,
}

impl Release {
    pub fn as_json(&self) -> Value {
        json!({
            "current": self.current,
            "latest": self.latest,
            "download_url": self.download_url,
            "available": self.available,
        })
    }
}

fn parts(version: &str) -> Option<Vec<u64>> {
    let v: Vec<_> = version.split('.').map(|p| p.parse::<u64>().ok()).collect();
    v.into_iter().collect()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    parts(latest).zip(parts(current)).map(|(a, b)| a > b).unwrap_or(false)
}

pub async fn check(cfg: &Config) -> Result<Release, String> {
    let client = crate::proc::build_http_client(cfg);
    let base = crate::config::server_http_base(cfg);
    let response = client
        .get(format!("{}/api/v1/public/site-config", base))
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(|e| format!("无法获取版本信息: {}", e))?;
    if !response.status().is_success() {
        return Err(format!("版本服务暂不可用 (HTTP {})", response.status()));
    }
    let site: Value = response.json().await.map_err(|_| "版本信息格式无效".to_string())?;
    let latest = site.pointer("/download_links/version").and_then(Value::as_str).unwrap_or("").trim_start_matches('v').to_string();
    let current = env!("CARGO_PKG_VERSION").to_string();
    if latest.is_empty() || parts(&latest).is_none() {
        return Ok(Release { current, latest, download_url: String::new(), available: false });
    }
    // Use the release's raw CLI, never the graphical Windows installer.
    let platform = if cfg!(windows) {
        "agentlink-x86_64-pc-windows-msvc.exe"
    } else if cfg!(target_os = "macos") && cfg!(target_arch = "aarch64") {
        "agentlink-aarch64-apple-darwin"
    } else if cfg!(target_arch = "aarch64") {
        "agentlink-aarch64-unknown-linux-gnu"
    } else {
        "agentlink-x86_64-unknown-linux-gnu"
    };
    let download_url = format!("https://github.com/MrWoods1692/agentlink/releases/download/v{}/{}", latest, platform);
    let available = is_newer(&latest, &current);
    Ok(Release { current, latest, download_url, available })
}

pub async fn install(cfg: &Config, release: &Release) -> Result<(), String> {
    if !release.available {
        return Err("当前已是最新版本".into());
    }
    if !release.download_url.starts_with("https://") {
        return Err("更新下载地址必须使用 HTTPS".into());
    }
    let response = crate::proc::build_http_client(cfg)
        .get(&release.download_url)
        .timeout(Duration::from_secs(180))
        .send()
        .await
        .map_err(|e| format!("下载更新失败: {}", e))?;
    if !response.status().is_success() {
        return Err(format!("下载更新失败 (HTTP {})", response.status()));
    }
    let bytes = response.bytes().await.map_err(|e| format!("读取更新文件失败: {}", e))?;
    if bytes.len() < 1024 * 1024 || bytes.starts_with(b"<") {
        return Err("更新文件校验失败，请前往官网下载完整客户端".into());
    }
    let dir = crate::config::home_dir().join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let downloaded = dir.join(format!("agentlink-v{}{}", release.latest, std::env::consts::EXE_SUFFIX));
    std::fs::write(&downloaded, &bytes).map_err(|e| format!("保存更新失败: {}", e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&downloaded, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    let current = std::env::current_exe().map_err(|e| format!("无法定位当前程序: {}", e))?;
    let old: PathBuf = current.with_extension("old.exe");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&current, &old).map_err(|e| format!("替换当前版本失败: {}", e))?;
    if let Err(e) = std::fs::copy(&downloaded, &current) {
        let _ = std::fs::rename(&old, &current);
        return Err(format!("安装更新失败，已保留原版本: {}", e));
    }
    crate::panel::spawn_detached_self(&format!("restart-waiter {}", std::process::id()));
    tokio::spawn(async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        std::process::exit(0);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::is_newer;

    #[test]
    fn compares_versions_not_release_order() {
        assert!(is_newer("1.1.0", "1.0.9"));
        assert!(is_newer("2.0.0", "1.99.0"));
        assert!(!is_newer("1.0.3", "1.0.3"));
        assert!(!is_newer("1.0.2", "1.0.3"));
        assert!(!is_newer("latest", "1.0.3"));
    }
}
