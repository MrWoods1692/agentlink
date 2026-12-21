//! Self-update pipeline.
//!
//! Design goals:
//! - Prefer the control-plane configured download URL for this platform (with a GitHub release fallback).
//! - Stream the download to disk and verify magic bytes, size and the new binary's `--version` before touching the installed copy.
//! - Replace the binary through an external helper process (never overwrite a running executable directly).
//! - Stop old daemon processes first, clean stale `.old` files, and restart the daemon only after the new
//!   binary is in place, so an update can never leave two conflicting versions running.
//! - Support unattended auto-update from the daemon (only when the install directory is writable) and
//!   elevated updates on Windows when the binary lives in a protected directory such as Program Files.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::config::Config;

pub const GITHUB_REPO: &str = "MrWoods1692/agentlink";
/// Grace period between reporting "staging" and touching the target executable. Gives the
/// initiating process (panel request / auto-update task) time to return and exit cleanly.
const APPLY_GRACE_MS: u64 = 1000;
const MIN_BINARY_BYTES: u64 = 512 * 1024;
const MAX_BINARY_BYTES: u64 = 256 * 1024 * 1024;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateOrigin {
    /// `agentlink update` from a terminal: wait for the helper and restart the daemon if it was running.
    Cli,
    /// Update initiated by the running daemon (panel button or auto-update task). The daemon exits
    /// itself and a non-elevated waiter restarts it once the replacement is complete.
    Daemon { allow_elevation: bool },
}

#[derive(Debug, Clone)]
pub struct InstallResult {
    pub version: String,
    pub restarted: bool,
}

// ---------------------------------------------------------------------------
// Version comparison
// ---------------------------------------------------------------------------

pub fn normalize_version(v: &str) -> String {
    v.trim().trim_start_matches(['v', 'V']).trim().to_string()
}

pub fn parse_version(v: &str) -> Option<Vec<u64>> {
    let s = normalize_version(v);
    let core = s.split(['-', '+']).next().unwrap_or("").trim();
    if core.is_empty() {
        return None;
    }
    let parts: Vec<u64> = core.split('.').map(|p| p.parse::<u64>().ok()).collect::<Option<Vec<_>>>()?;
    if parts.is_empty() {
        None
    } else {
        Some(parts)
    }
}

pub fn compare_versions(a: &str, b: &str) -> Option<Ordering> {
    let mut pa = parse_version(a)?;
    let mut pb = parse_version(b)?;
    let len = pa.len().max(pb.len());
    pa.resize(len, 0);
    pb.resize(len, 0);
    Some(pa.cmp(&pb))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    compare_versions(latest, current) == Some(Ordering::Greater)
}

fn version_at_least(found: &str, minimum: &str) -> bool {
    matches!(compare_versions(found, minimum), Some(Ordering::Greater) | Some(Ordering::Equal))
}

// ---------------------------------------------------------------------------
// Platform asset selection
// ---------------------------------------------------------------------------

pub fn platform_asset() -> &'static str {
    if cfg!(windows) {
        if cfg!(target_arch = "aarch64") {
            "agentlink-aarch64-pc-windows-msvc.exe"
        } else {
            "agentlink-x86_64-pc-windows-msvc.exe"
        }
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "agentlink-aarch64-apple-darwin"
        } else {
            "agentlink-x86_64-apple-darwin"
        }
    } else if cfg!(target_arch = "aarch64") {
        "agentlink-aarch64-unknown-linux-gnu"
    } else {
        "agentlink-x86_64-unknown-linux-gnu"
    }
}

pub fn platform_link_key() -> &'static str {
    if cfg!(windows) {
        if cfg!(target_arch = "aarch64") {
            "windows_arm64"
        } else {
            "windows_x64"
        }
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "macos_arm64"
        } else {
            "macos_intel"
        }
    } else if cfg!(target_arch = "aarch64") {
        "linux_arm64"
    } else {
        "linux_x64"
    }
}

/// Update downloads must use HTTPS. Debug builds additionally allow loopback HTTP endpoints so the
/// self-update flow can be exercised against a local test server (release builds compile this out).
pub fn update_url_allowed(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    #[cfg(debug_assertions)]
    {
        if let Some(rest) = url.strip_prefix("http://") {
            let authority = rest.split('/').next().unwrap_or("");
            let host = if authority.starts_with('[') {
                authority.split(']').next().unwrap_or("").trim_start_matches('[')
            } else {
                authority.split(':').next().unwrap_or("")
            };
            if matches!(host, "127.0.0.1" | "localhost" | "::1") {
                return true;
            }
        }
    }
    false
}

/// Pick the platform download URL from the public site config, falling back to the pinned GitHub release asset.
pub fn resolve_download_url(site: &Value, latest: &str) -> String {
    if let Some(url) = site
        .get("download_links")
        .and_then(|v| v.get(platform_link_key()))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| update_url_allowed(u))
    {
        return url.to_string();
    }
    format!(
        "https://github.com/{}/releases/download/v{}/{}",
        GITHUB_REPO,
        normalize_version(latest),
        platform_asset()
    )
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
    let latest = normalize_version(
        site.pointer("/download_links/version")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    let current = env!("CARGO_PKG_VERSION").to_string();
    if latest.is_empty() || parse_version(&latest).is_none() {
        return Ok(Release { current, latest, download_url: String::new(), available: false });
    }
    let download_url = resolve_download_url(&site, &latest);
    let available = is_newer(&latest, &current);
    Ok(Release { current, latest, download_url, available })
}

// ---------------------------------------------------------------------------
// Download & binary verification
// ---------------------------------------------------------------------------

fn magic_ok(bytes: &[u8]) -> bool {
    if cfg!(windows) {
        bytes.starts_with(b"MZ")
    } else if cfg!(target_os = "macos") {
        matches!(
            bytes.get(0..4),
            Some([0xfe, 0xed, 0xfa, 0xce])
                | Some([0xce, 0xfa, 0xed, 0xfe])
                | Some([0xfe, 0xed, 0xfa, 0xcf])
                | Some([0xcf, 0xfa, 0xed, 0xfe])
                | Some([0xca, 0xfe, 0xba, 0xbe])
                | Some([0xbe, 0xba, 0xfe, 0xca])
        )
    } else {
        bytes.starts_with(b"\x7fELF")
    }
}

pub fn binary_version(bin: &Path) -> Result<String, String> {
    let output = Command::new(bin)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("无法执行更新文件校验: {}", e))?;
    if !output.status.success() {
        return Err(format!("更新文件无法正常运行 (退出码 {:?})", output.status.code()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let token = stdout
        .split_whitespace()
        .last()
        .map(str::trim)
        .unwrap_or("");
    let version = normalize_version(token);
    if parse_version(&version).is_none() {
        return Err("更新文件版本号无法识别".into());
    }
    Ok(version)
}

/// Verify a candidate binary is a real executable of at least the advertised version.
fn verify_candidate(bin: &Path, minimum: &str) -> Result<String, String> {
    if !bin.exists() {
        return Err("更新文件不存在".into());
    }
    let mut file = fs::File::open(bin).map_err(|e| format!("无法读取更新文件: {}", e))?;
    let mut head = [0u8; 4];
    let n = file.read(&mut head).unwrap_or(0);
    if n < 4 || !magic_ok(&head[..n]) {
        return Err("更新文件格式校验失败，请前往官网下载完整客户端".into());
    }
    drop(file);
    let found = binary_version(bin)?;
    if !version_at_least(&found, minimum) {
        return Err(format!("下载的更新版本为 v{}，低于服务端声明的 v{}", found, minimum));
    }
    Ok(found)
}

pub fn cleanup_stale_files() {
    let updates = crate::config::home_dir().join("updates");
    if let Ok(entries) = fs::read_dir(&updates) {
        let now = std::time::SystemTime::now();
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let is_download_tmp = name.contains(".download");
            let is_old_job = name.starts_with("job-") || name.starts_with("apply-") || name.starts_with("cancel-");
            let stale = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| now.duration_since(t).ok())
                .map(|d| d > Duration::from_secs(24 * 3600))
                .unwrap_or(false);
            if is_download_tmp || (is_old_job && stale) {
                let _ = fs::remove_file(path);
            }
        }
    }
    // Remove leftover backup binaries next to the running executable (best effort; locked files are skipped).
    if let Ok(exe) = std::env::current_exe() {
        let exe = normalize_exe_path(exe);
        if let (Some(dir), Some(stem)) = (exe.parent(), exe.file_stem().and_then(|s| s.to_str())) {
            if let Ok(entries) = fs::read_dir(dir) {
                let prefix = format!("{}.old", stem);
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.starts_with(&prefix) && name != format!("{}{}", stem, std::env::consts::EXE_SUFFIX) {
                        let _ = fs::remove_file(entry.path());
                    }
                }
            }
        }
    }
}

fn download_tmp_path(dir: &Path, version: &str) -> PathBuf {
    dir.join(format!("agentlink-v{}.download{}", version, std::env::consts::EXE_SUFFIX))
}

fn final_download_path(dir: &Path, version: &str) -> PathBuf {
    dir.join(format!("agentlink-v{}{}", version, std::env::consts::EXE_SUFFIX))
}

async fn download_and_verify(cfg: &Config, release: &Release) -> Result<PathBuf, String> {
    if !update_url_allowed(&release.download_url) {
        return Err("更新下载地址必须使用 HTTPS".into());
    }
    let dir = crate::config::home_dir().join("updates");
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建更新目录: {}", e))?;
    cleanup_stale_files();
    let part = download_tmp_path(&dir, &release.latest);
    let _ = fs::remove_file(&part);
    let response = crate::proc::build_http_client(cfg)
        .get(&release.download_url)
        .timeout(Duration::from_secs(600))
        .send()
        .await
        .map_err(|e| format!("下载更新失败: {}", e))?;
    if !response.status().is_success() {
        return Err(format!("下载更新失败 (HTTP {})", response.status()));
    }
    let mut file = fs::File::create(&part).map_err(|e| format!("保存更新失败: {}", e))?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let mut response = response;
    while let Some(chunk) = response.chunk().await.map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("读取更新文件失败: {}", e)
    })? {
        total += chunk.len() as u64;
        if total > MAX_BINARY_BYTES {
            let _ = fs::remove_file(&part);
            return Err("更新文件大小异常，已取消更新".into());
        }
        hasher.update(&chunk);
        file.write_all(&chunk).map_err(|e| {
            let _ = fs::remove_file(&part);
            format!("保存更新失败: {}", e)
        })?;
    }
    file.flush().map_err(|e| e.to_string())?;
    file.sync_all().ok();
    drop(file);
    if total < MIN_BINARY_BYTES {
        let _ = fs::remove_file(&part);
        return Err("更新文件校验失败（文件过小），请前往官网下载完整客户端".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&part, fs::Permissions::from_mode(0o755));
    }
    if let Err(e) = verify_candidate(&part, &release.latest) {
        let _ = fs::remove_file(&part);
        return Err(format!("{}，请前往官网下载完整客户端", e));
    }
    let _hash = hex::encode(hasher.finalize());
    let final_path = final_download_path(&dir, &release.latest);
    let _ = fs::remove_file(&final_path);
    fs::rename(&part, &final_path).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("保存更新失败: {}", e)
    })?;
    Ok(final_path)
}

// ---------------------------------------------------------------------------
// Helper job / status files
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ApplyJob {
    target: String,
    source: String,
    status_file: String,
    /// Minimum acceptable version (the version advertised by the control plane).
    min_version: String,
    /// Version of the currently running binary (used for verification messages).
    #[serde(default)]
    current_version: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ApplyStatus {
    #[serde(default)]
    stage: String,
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    message: Option<String>,
}

impl ApplyStatus {
    fn is_final(&self) -> bool {
        self.stage == "done" || (self.stage.is_empty() && self.error.is_some())
    }
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, &data).map_err(|e| format!("写入 {} 失败: {}", tmp.display(), e))?;
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path).map_err(|e| format!("写入 {} 失败: {}", path.display(), e))?;
    }
    Ok(())
}

fn read_status(path: &Path) -> Option<ApplyStatus> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str::<ApplyStatus>(&text).ok()
}

fn write_status(path: &Path, status: &ApplyStatus) {
    let _ = write_json_atomic(path, status);
}

fn normalize_exe_path(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    p
}

fn target_dir_writable(target: &Path) -> bool {
    let Some(dir) = target.parent() else {
        return false;
    };
    let probe = dir.join(format!(".agentlink-write-test-{}", std::process::id()));
    match fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(f) => {
            drop(f);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn cleanup_target_backups(target: &Path) {
    let (Some(dir), Some(stem)) = (target.parent(), target.file_stem().and_then(|s| s.to_str())) else {
        return;
    };
    if let Ok(entries) = fs::read_dir(dir) {
        let prefix = format!("{}.old", stem);
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(&prefix) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Daemon process control
// ---------------------------------------------------------------------------

/// PID of a live AgentLink daemon for this home directory (pid file or lock file).
pub fn running_daemon_pid() -> Option<u32> {
    if let Some(pid) = crate::commands::read_pid() {
        if crate::commands::pid_alive(pid) {
            return Some(pid);
        }
    }
    let lock_pid = fs::read_to_string(crate::config::lock_path())
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok());
    lock_pid.filter(|pid| crate::commands::pid_alive(*pid))
}

fn stop_daemon_pid(pid: u32) {
    if !crate::commands::pid_alive(pid) {
        return;
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill").args(["-TERM", &pid.to_string()]).status();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline && crate::commands::pid_alive(pid) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if crate::commands::pid_alive(pid) {
            let _ = Command::new("kill").args(["-KILL", &pid.to_string()]).status();
        }
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && crate::commands::pid_alive(pid) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(windows)]
fn stop_other_agentlink_daemons_windows() {
    use std::os::windows::process::CommandExt;
    // Kill every AgentLink daemon ("... run", including binaries from an older installation path),
    // while never touching the updating CLI, the helper, the waiter or `restart-waiter` processes.
    let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
Get-CimInstance Win32_Process | Where-Object {
  $_.Name -like 'agentlink*.exe' -and $_.CommandLine -match '(?i)(^|[\s"])run([\s"]|$)'
} | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
"#;
    let _ = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .status();
}

/// Stop daemons that could keep the target executable locked. `self_pid` is never killed.
fn stop_daemons_for_replace(target_pid: Option<u32>) {
    if let Some(pid) = target_pid {
        stop_daemon_pid(pid);
    }
    if let Some(pid) = running_daemon_pid() {
        stop_daemon_pid(pid);
    }
    #[cfg(windows)]
    {
        stop_other_agentlink_daemons_windows();
        std::thread::sleep(Duration::from_millis(300));
    }
    #[cfg(not(windows))]
    {
        let _ = target_pid;
    }
}

// ---------------------------------------------------------------------------
// Helper: __apply-update
// ---------------------------------------------------------------------------

fn helper_fail(status_path: &Path, code: &str, message: String) -> Result<(), String> {
    write_status(
        status_path,
        &ApplyStatus {
            stage: "done".into(),
            ok: false,
            error: Some(message.clone()),
            code: Some(code.into()),
            version: None,
            message: Some(message.clone()),
        },
    );
    Err(message)
}

fn replace_target(target: &Path, staged: &Path) -> Result<Option<PathBuf>, (String, String)> {
    let Some(dir) = target.parent() else {
        return Err(("REPLACE_FAILED".into(), "无法定位安装目录".into()));
    };
    let stem = target.file_stem().and_then(|s| s.to_str()).unwrap_or("agentlink");
    let backup = dir.join(format!("{}.old{}", stem, std::env::consts::EXE_SUFFIX));
    // Clean stale backups first (ignore failures: an old process may still hold one).
    let _ = fs::remove_file(&backup);

    #[cfg(not(windows))]
    {
        let _ = backup;
        fs::rename(staged, target).map_err(|e| ("REPLACE_FAILED".into(), format!("替换程序文件失败: {}", e)))?;
        Ok(None)
    }
    #[cfg(windows)]
    {
        let had_target = target.exists();
        let mut moved_old = false;
        if had_target {
            let mut last_err = String::new();
            for _ in 0..25 {
                match fs::rename(target, &backup) {
                    Ok(()) => {
                        moved_old = true;
                        break;
                    }
                    Err(e) => {
                        last_err = e.to_string();
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            }
            if !moved_old {
                return Err((
                    "REPLACE_FAILED".into(),
                    format!("无法移走正在运行的旧版本（请先执行 agentlink stop 后重试）: {}", last_err),
                ));
            }
        }
        let mut replaced = false;
        let mut last_err = String::new();
        for _ in 0..25 {
            match fs::rename(staged, target) {
                Ok(()) => {
                    replaced = true;
                    break;
                }
                Err(e) => {
                    last_err = e.to_string();
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
        if !replaced {
            if moved_old && !target.exists() {
                let _ = fs::rename(&backup, target);
            }
            return Err(("REPLACE_FAILED".into(), format!("写入新版本失败: {}", last_err)));
        }
        Ok(if moved_old { Some(backup) } else { None })
    }
}

#[cfg(windows)]
fn rollback_target(target: &Path, backup: &Option<PathBuf>) {
    if let Some(backup) = backup {
        if backup.exists() {
            let failed = target.with_extension("failed.exe");
            let _ = fs::remove_file(&failed);
            let _ = fs::rename(target, &failed);
            let _ = fs::rename(backup, target);
            let _ = fs::remove_file(&failed);
        }
    }
}

fn apply_update_job(job_path: &Path) -> Result<(), String> {
    let job_text = fs::read_to_string(job_path).map_err(|e| format!("读取更新任务失败: {}", e))?;
    let job: ApplyJob = serde_json::from_str(&job_text).map_err(|e| format!("解析更新任务失败: {}", e))?;
    let status_path = PathBuf::from(&job.status_file);
    let target = PathBuf::from(&job.target);
    let source = PathBuf::from(&job.source);

    write_status(
        &status_path,
        &ApplyStatus {
            stage: "preparing".into(),
            ok: false,
            error: None,
            code: None,
            version: Some(job.min_version.clone()),
            message: Some("正在校验更新文件".into()),
        },
    );

    if !target.exists() {
        return helper_fail(&status_path, "TARGET_MISSING", format!("目标程序不存在: {}", target.display()));
    }
    if !source.exists() {
        return helper_fail(&status_path, "SOURCE_MISSING", format!("下载的更新文件不存在: {}", source.display()));
    }
    if !target_dir_writable(&target) {
        #[cfg(windows)]
        {
            return helper_fail(
                &status_path,
                "ELEVATION_REQUIRED",
                "更新需要写入当前安装目录，请允许管理员权限（UAC）后重试".into(),
            );
        }
        #[cfg(not(windows))]
        {
            return helper_fail(
                &status_path,
                "ELEVATION_REQUIRED",
                "当前程序目录无写入权限，请使用 sudo agentlink update 或以有权限的用户手动替换可执行文件".into(),
            );
        }
    }

    let dir = target.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let staged = dir.join(format!(
        ".agentlink-new-{}{}",
        std::process::id(),
        std::env::consts::EXE_SUFFIX
    ));
    let _ = fs::remove_file(&staged);
    if let Err(e) = fs::copy(&source, &staged) {
        let _ = fs::remove_file(&staged);
        return helper_fail(&status_path, "WRITE_FAILED", format!("准备新版本文件失败: {}", e));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755));
    }
    if let Ok(f) = fs::OpenOptions::new().write(true).open(&staged) {
        f.sync_all().ok();
    }
    let found_version = match verify_candidate(&staged, &job.min_version) {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_file(&staged);
            return helper_fail(&status_path, "VERIFY_FAILED", e);
        }
    };

    write_status(
        &status_path,
        &ApplyStatus {
            stage: "staging".into(),
            ok: false,
            error: None,
            code: None,
            version: Some(found_version.clone()),
            message: Some("更新文件已校验，等待切换".into()),
        },
    );
    // Let the initiator deliver its response / exit cleanly before we stop the old daemon.
    std::thread::sleep(Duration::from_millis(APPLY_GRACE_MS));
    write_status(
        &status_path,
        &ApplyStatus {
            stage: "applying".into(),
            ok: false,
            error: None,
            code: None,
            version: Some(found_version.clone()),
            message: Some("正在停止旧版本并替换程序文件".into()),
        },
    );

    let _ = job.current_version;
    #[cfg(windows)]
    let backup: Option<PathBuf>;
    #[cfg(not(windows))]
    let backup: Option<PathBuf> = None;

    #[cfg(windows)]
    {
        stop_daemons_for_replace(running_daemon_pid());
        match replace_target(&target, &staged) {
            Ok(b) => backup = b,
            Err((code, msg)) => {
                let _ = fs::remove_file(&staged);
                return helper_fail(&status_path, &code, msg);
            }
        }
    }
    #[cfg(not(windows))]
    {
        match replace_target(&target, &staged) {
            Ok(b) => backup = b,
            Err((code, msg)) => {
                let _ = fs::remove_file(&staged);
                return helper_fail(&status_path, &code, msg);
            }
        }
        // Atomic replacement finished while the old daemon kept running; now stop it so the waiter
        // (or service manager) can restart the new binary.
        stop_daemons_for_replace(running_daemon_pid());
    }

    // Verify the installed binary actually runs.
    match verify_candidate(&target, &job.min_version) {
        Ok(installed_version) => {
            cleanup_target_backups(&target);
            cleanup_stale_files();
            write_status(
                &status_path,
                &ApplyStatus {
                    stage: "done".into(),
                    ok: true,
                    error: None,
                    code: None,
                    version: Some(installed_version.clone()),
                    message: Some(format!("已安装 v{}", installed_version)),
                },
            );
            Ok(())
        }
        Err(e) => {
            #[cfg(windows)]
            rollback_target(&target, &backup);
            helper_fail(&status_path, "VERIFY_FAILED", format!("新版本校验失败，已尝试恢复原版本: {}", e))
        }
    }
}

/// Entry point for the hidden `__apply-update --job <file>` helper subcommand.
pub fn run_apply_helper(job_path: &Path) -> Result<(), String> {
    apply_update_job(job_path)
}

// ---------------------------------------------------------------------------
// Helper: __apply-waiter (non-elevated daemon restart after replacement)
// ---------------------------------------------------------------------------

/// Entry point for the hidden `__apply-waiter` subcommand.
pub fn run_apply_waiter(target: PathBuf, status_file: PathBuf, parent_pid: u32, requested_version: String) {
    let target = normalize_exe_path(target);
    let wait_deadline = Instant::now() + Duration::from_secs(180);
    while crate::commands::pid_alive(parent_pid) && Instant::now() < wait_deadline {
        std::thread::sleep(Duration::from_millis(150));
    }
    // Wait for the helper to report the final outcome (replacement finished or failed).
    let result_deadline = Instant::now() + Duration::from_secs(120);
    let mut final_status: Option<ApplyStatus> = None;
    loop {
        if let Some(st) = read_status(&status_file) {
            if st.is_final() {
                final_status = Some(st);
                break;
            }
        }
        if Instant::now() >= result_deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    let cfg = crate::config::load_config();
    let logs = crate::config::logs_dir();
    match &final_status {
        Some(st) if st.ok => {
            let version = st.version.clone().unwrap_or_else(|| requested_version.clone());
            crate::logs::system(
                &logs,
                cfg.log_max_mb,
                json!({"event": "update_applied", "version": version, "restarted": true}),
            );
        }
        Some(st) => {
            let msg = st
                .error
                .clone()
                .or_else(|| st.message.clone())
                .unwrap_or_else(|| "未知错误".into());
            crate::logs::system(
                &logs,
                cfg.log_max_mb,
                json!({"event": "update_failed", "version": requested_version, "error": msg, "code": st.code}),
            );
        }
        None => {
            crate::logs::system(
                &logs,
                cfg.log_max_mb,
                json!({"event": "update_failed", "version": requested_version, "error": "等待更新结果超时"}),
            );
        }
    }
            let _ = fs::remove_file(&status_file);
    // Always bring the service back (new version on success, old version if replacement failed).
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if crate::update::running_daemon_pid().is_none() {
            if let Err(e) = crate::commands::spawn_daemon_exe(&target) {
                crate::logs::system(
                    &logs,
                    cfg.log_max_mb,
                    json!({"event": "update_restart_failed", "error": e}),
                );
            }
            break;
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

// ---------------------------------------------------------------------------
// Launching helpers
// ---------------------------------------------------------------------------

fn detached_command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x00000008 | 0x00000200);
    }
    cmd
}

#[cfg(windows)]
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

#[cfg(windows)]
fn spawn_helper_direct(source: &Path, job_path: &Path) -> Result<Child, String> {
    detached_command(source)
        .arg("__apply-update")
        .arg("--job")
        .arg(job_path)
        .spawn()
        .map_err(|e| format!("启动更新助手失败: {}", e))
}

#[cfg(not(windows))]
fn spawn_helper_direct(source: &Path, job_path: &Path) -> Result<Child, String> {
    detached_command(source)
        .arg("__apply-update")
        .arg("--job")
        .arg(job_path)
        .spawn()
        .map_err(|e| format!("启动更新助手失败: {}", e))
}

#[cfg(windows)]
fn helper_argument_list(job_path: &Path) -> String {
    let job_arg = format!("\"{}\"", job_path.display());
    format!("@('__apply-update', '--job', {})", ps_quote(&job_arg))
}

#[cfg(windows)]
fn run_helper_elevated_blocking(source: &Path, job_path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let script = format!(
        "$ErrorActionPreference='Stop'; try {{ $p = Start-Process -FilePath {} -ArgumentList {} -Verb RunAs -WindowStyle Hidden -PassThru -Wait; if ($p.ExitCode -ne 0) {{ exit 1 }} }} catch {{ exit 2 }}",
        ps_quote(&source.to_string_lossy()),
        helper_argument_list(job_path)
    );
    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .status()
        .map_err(|e| format!("无法启动管理员更新进程: {}", e))?;
    if !status.success() {
        return Err("已取消管理员授权或提权失败；可右键以管理员身份运行终端后重试".into());
    }
    Ok(())
}

#[cfg(windows)]
fn spawn_helper_elevated_detached(source: &Path, job_path: &Path, cancel_path: &Path) -> Result<Child, String> {
    use std::os::windows::process::CommandExt;
    let script = format!(
        "$ErrorActionPreference='Stop'; try {{ Start-Process -FilePath {} -ArgumentList {} -Verb RunAs -WindowStyle Hidden | Out-Null }} catch {{ Set-Content -LiteralPath {} -Value ($_.Exception.Message -replace '[\\r\\n]+',' ') -Encoding UTF8; exit 1 }}",
        ps_quote(&source.to_string_lossy()),
        helper_argument_list(job_path),
        ps_quote(&cancel_path.to_string_lossy())
    );
    Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|e| format!("无法启动管理员更新进程: {}", e))
}

#[cfg(not(windows))]
fn run_helper_elevated_blocking(_source: &Path, _job_path: &Path) -> Result<(), String> {
    Err("当前程序目录无写入权限，请使用 sudo agentlink update 后重试".into())
}

fn spawn_waiter(target: &Path, status_path: &Path, parent_pid: u32, version: &str) -> Result<Child, String> {
    let exe = normalize_exe_path(std::env::current_exe().map_err(|e| e.to_string())?);
    let mut cmd = detached_command(&exe);
    cmd.arg("__apply-waiter")
        .arg("--target")
        .arg(target)
        .arg("--status")
        .arg(status_path)
        .arg("--parent-pid")
        .arg(parent_pid.to_string())
        .arg("--version")
        .arg(version);
    cmd.spawn().map_err(|e| format!("启动更新等待进程失败: {}", e))
}

/// Wait until the helper reports that it has started, finished, or failed.
/// Returns Ok when the helper successfully reached the staging/applying/done(ok) stage.
fn wait_helper_signal(
    status_path: &Path,
    cancel_path: &Path,
    child: &mut Option<Child>,
    timeout: Duration,
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(st) = read_status(status_path) {
            if st.is_final() {
                if st.ok {
                    return Ok(());
                }
                let msg = st.error.or(st.message).unwrap_or_else(|| "更新助手执行失败".into());
                return Err(msg);
            }
            if st.stage == "staging" || st.stage == "applying" {
                return Ok(());
            }
        }
        if let Ok(msg) = fs::read_to_string(cancel_path) {
            let msg = msg.trim();
            return Err(if msg.is_empty() {
                "已取消管理员授权或提权失败".into()
            } else {
                format!("无法获得管理员权限: {}", msg)
            });
        }
        if let Some(ch) = child.as_mut() {
            if let Ok(Some(exit)) = ch.try_wait() {
                // Helper may have exited right after writing its final status.
                if let Some(st) = read_status(status_path) {
                    if st.ok {
                        return Ok(());
                    }
                    if st.is_final() {
                        let msg = st.error.or(st.message).unwrap_or_else(|| "更新助手执行失败".into());
                        return Err(msg);
                    }
                }
                if exit.success() {
                    // e.g. PowerShell launcher for an elevated helper: keep waiting for the helper's status file.
                    *child = None;
                } else {
                    return Err(format!("更新助手异常退出 ({})", exit));
                }
            }
        }
        if Instant::now() >= deadline {
            return Err("等待更新助手启动超时".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn helper_status_result(status_path: &Path) -> Result<(), String> {
    match read_status(status_path) {
        Some(st) if st.ok => Ok(()),
        Some(st) => Err(st.error.or(st.message).unwrap_or_else(|| "更新助手执行失败".into())),
        None => Err("更新助手未返回结果".into()),
    }
}

// ---------------------------------------------------------------------------
// Public install entry
// ---------------------------------------------------------------------------

pub async fn install(cfg: &Config, release: &Release, origin: UpdateOrigin) -> Result<InstallResult, String> {
    if !release.available {
        return Err("当前已是最新版本".into());
    }
    let source = download_and_verify(cfg, release).await?;
    let target = normalize_exe_path(std::env::current_exe().map_err(|e| format!("无法定位当前程序: {}", e))?);
    let updates_dir = crate::config::home_dir().join("updates");
    fs::create_dir_all(&updates_dir).map_err(|e| e.to_string())?;
    let stamp = format!("{}-{}", chrono::Utc::now().timestamp_millis(), std::process::id());
    let status_path = updates_dir.join(format!("apply-{}.json", stamp));
    let job_path = updates_dir.join(format!("job-{}.json", stamp));
    let cancel_path = updates_dir.join(format!("cancel-{}.json", stamp));
    let _ = fs::remove_file(&status_path);
    let _ = fs::remove_file(&cancel_path);
    let job = ApplyJob {
        target: target.to_string_lossy().to_string(),
        source: source.to_string_lossy().to_string(),
        status_file: status_path.to_string_lossy().to_string(),
        min_version: release.latest.clone(),
        current_version: env!("CARGO_PKG_VERSION").to_string(),
    };
    let cleanup = |job_path: &Path, cancel_path: &Path, status_path: &Path| {
        let _ = fs::remove_file(job_path);
        let _ = fs::remove_file(cancel_path);
        let _ = fs::remove_file(status_path);
    };
    let writable = target_dir_writable(&target);

    match origin {
        UpdateOrigin::Cli => {
            if !writable {
                if cfg!(windows) {
                    // Elevation path: helper is launched through PowerShell and blocks until it finishes.
                    cleanup(&job_path, &cancel_path, &status_path);
                    write_json_atomic(&job_path, &job)?;
                    let was_running = running_daemon_pid().is_some();
                    let run = run_helper_elevated_blocking(&source, &job_path);
                    let outcome = match read_status(&status_path) {
                        Some(_) => helper_status_result(&status_path),
                        None => Err(run.err().unwrap_or_else(|| "更新助手未返回结果".into())),
                    };
                    cleanup(&job_path, &cancel_path, &status_path);
                    outcome?;
                    cleanup_stale_files();
                    let mut restarted = false;
                    if was_running {
                        crate::commands::spawn_daemon_exe(&target)?;
                        restarted = true;
                    }
                    return Ok(InstallResult { version: release.latest.clone(), restarted });
                } else {
                    return Err("当前程序目录无写入权限，请使用 sudo agentlink update 后重试".into());
                }
            }
            write_json_atomic(&job_path, &job)?;
            let was_running = running_daemon_pid().is_some();
            let mut child = match spawn_helper_direct(&source, &job_path) {
                Ok(c) => c,
                Err(e) => {
                    cleanup(&job_path, &cancel_path, &status_path);
                    return Err(e);
                }
            };
            let _ = child.wait();
            let outcome = helper_status_result(&status_path);
            cleanup(&job_path, &cancel_path, &status_path);
            outcome?;
            cleanup_stale_files();
            let mut restarted = false;
            if was_running {
                crate::commands::spawn_daemon_exe(&target)?;
                restarted = true;
            }
            Ok(InstallResult { version: release.latest.clone(), restarted })
        }
        UpdateOrigin::Daemon { allow_elevation } => {
            if !writable {
                if cfg!(windows) && allow_elevation {
                    // Fall through to elevated detached helper below.
                } else {
                    let msg = if cfg!(windows) {
                        "当前安装目录需要管理员权限才能更新；已跳过静默自动更新，可在本地管理面板点击“立即更新”或重新安装新版客户端".to_string()
                    } else {
                        "当前程序目录无写入权限，无法自动更新；请使用 sudo agentlink update 或重新安装".to_string()
                    };
                    cleanup(&job_path, &cancel_path, &status_path);
                    return Err(msg);
                }
            }
            write_json_atomic(&job_path, &job)?;
            let parent_pid = std::process::id();
            let mut waiter = match spawn_waiter(&target, &status_path, parent_pid, &release.latest) {
                Ok(w) => w,
                Err(e) => {
                    cleanup(&job_path, &cancel_path, &status_path);
                    return Err(e);
                }
            };
            let mut helper_child: Option<Child>;
            let mut cancel_for_wait: Option<PathBuf> = None;
            let mut elevated = false;
            if writable {
                match spawn_helper_direct(&source, &job_path) {
                    Ok(c) => helper_child = Some(c),
                    Err(e) => {
                        let _ = waiter.kill();
                        cleanup(&job_path, &cancel_path, &status_path);
                        return Err(e);
                    }
                }
            } else {
                #[cfg(windows)]
                {
                    elevated = true;
                    cancel_for_wait = Some(cancel_path.clone());
                    match spawn_helper_elevated_detached(&source, &job_path, &cancel_path) {
                        Ok(c) => helper_child = Some(c),
                        Err(e) => {
                            let _ = waiter.kill();
                            cleanup(&job_path, &cancel_path, &status_path);
                            return Err(e);
                        }
                    }
                }
                #[cfg(not(windows))]
                {
                    let _ = waiter.kill();
                    cleanup(&job_path, &cancel_path, &status_path);
                    return Err("当前程序目录无写入权限，无法自动更新".into());
                }
            }
            let timeout = if elevated { Duration::from_secs(180) } else { Duration::from_secs(30) };
            let wait_cancel = cancel_for_wait.unwrap_or_else(|| PathBuf::from("\0"));
            match wait_helper_signal(&status_path, &wait_cancel, &mut helper_child, timeout) {
                Ok(()) => {
                    // The waiter still needs the status file to learn the final outcome and restart the daemon.
                    let _ = fs::remove_file(&job_path);
                    let _ = fs::remove_file(&cancel_path);
                    Ok(InstallResult { version: release.latest.clone(), restarted: true })
                }
                Err(e) => {
                    let _ = waiter.kill();
                    cleanup(&job_path, &cancel_path, &status_path);
                    Err(e)
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Legacy restart waiter (kept for compatibility with older updaters)
// ---------------------------------------------------------------------------

pub fn legacy_restart_after_exit(pid: u32) {
    for _ in 0..300 {
        if !crate::commands::pid_alive(pid) {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // Older updaters could leave the previous daemon running; make sure it is gone before starting.
    stop_daemons_for_replace(running_daemon_pid());
    cleanup_stale_files();
    if let Err(e) = crate::commands::spawn_daemon() {
        eprintln!("重启守护进程失败: {}", e);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_numerically_not_lexicographically() {
        assert!(is_newer("1.1.0", "1.0.9"));
        assert!(is_newer("2.0.0", "1.99.0"));
        assert!(is_newer("1.0.10", "1.0.9"));
        assert!(is_newer("1.0.6", "1.0.5"));
        assert!(is_newer("v1.0.6", "1.0.5"));
        assert!(!is_newer("1.0.3", "1.0.3"));
        assert!(!is_newer("1.0.2", "1.0.3"));
        assert!(!is_newer("1.0.0", "1.0"));
        assert!(!is_newer("latest", "1.0.3"));
        assert!(is_newer("1.0.1", "1.0"));
        assert!(version_at_least("1.2.0", "1.0.5"));
        assert!(!version_at_least("1.0.4", "1.0.5"));
    }

    #[test]
    fn picks_configured_https_urls_and_falls_back_to_github() {
        let site = json!({
            "download_links": {
                "version": "v1.0.6",
                "windows_x64": "https://cdn.example.com/agentlink.exe",
                "windows_arm64": "http://insecure.example.com/agentlink.exe",
                "linux_x64": "https://agentlink.example.com/download/agentlink",
                "macos_arm64": ""
            }
        });
        let key = platform_link_key();
        let url = resolve_download_url(&site, "1.0.6");
        if key == "windows_x64" || key == "linux_x64" {
            assert!(url.starts_with("https://"));
            assert!(!url.contains("github.com"));
        } else if key == "macos_arm64" || key == "windows_arm64" {
            assert!(url.starts_with("https://github.com/MrWoods1692/agentlink/releases/download/v1.0.6/"));
        } else {
            assert!(url.contains("github.com"));
        }
        let fallback = resolve_download_url(&json!({}), "1.0.6");
        assert!(fallback.contains("/releases/download/v1.0.6/"));
        assert!(fallback.ends_with(platform_asset()));
    }

    #[test]
    fn magic_check_rejects_html_and_accepts_platform_headers() {
        assert!(!magic_ok(b"<html>not a binary</html>"));
        if cfg!(windows) {
            assert!(magic_ok(b"MZ\x90\x00"));
        } else if cfg!(target_os = "macos") {
            assert!(magic_ok(&[0xcf, 0xfa, 0xed, 0xfe]));
        } else {
            assert!(magic_ok(b"\x7fELF"));
        }
    }

    #[test]
    fn status_roundtrip_and_final_detection() {
        let dir = std::env::temp_dir().join(format!("agentlink-update-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("status.json");
        let staging = ApplyStatus { stage: "staging".into(), ..Default::default() };
        write_json_atomic(&path, &staging).unwrap();
        let read = read_status(&path).unwrap();
        assert_eq!(read.stage, "staging");
        assert!(!read.is_final());
        let done = ApplyStatus { stage: "done".into(), ok: true, version: Some("1.0.6".into()), ..Default::default() };
        write_json_atomic(&path, &done).unwrap();
        let read = read_status(&path).unwrap();
        assert!(read.is_final());
        assert!(read.ok);
        assert_eq!(read.version.as_deref(), Some("1.0.6"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_version_tokens() {
        assert_eq!(normalize_version("v1.0.6"), "1.0.6");
        assert_eq!(parse_version("1.0.6-rc1"), Some(vec![1, 0, 6]));
        assert_eq!(parse_version("latest"), None);
    }

    #[test]
    fn only_https_update_urls_are_accepted_in_release_builds() {
        assert!(update_url_allowed("https://github.com/a/b/releases/download/v1/file.exe"));
        assert!(!update_url_allowed("http://example.com/file.exe"));
        assert!(!update_url_allowed("ftp://example.com/file.exe"));
        #[cfg(debug_assertions)]
        {
            assert!(update_url_allowed("http://127.0.0.1:18081/agentlink.exe"));
            assert!(update_url_allowed("http://localhost:9000/file"));
            assert!(!update_url_allowed("http://127.0.0.1.evil.example/file"));
        }
    }
}
