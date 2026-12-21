use dialoguer::{Confirm, Input};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Duration;

use crate::config;
use crate::ctx::Ctx;
use crate::crypto::Identity as CryptoIdentity;
use crate::proc as sysproc;

pub fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    {
        // Do not filter by image name: after an in-place update the previous process may run from
        // `agentlink.old.exe`, and a restarted/exiting helper can have a versioned name.
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {}", pid), "/NH", "/FO", "CSV"])
            .output();
        return out.map(|o| {
            let stdout = String::from_utf8_lossy(&o.stdout);
            stdout.lines().any(|line| {
                let cols: Vec<&str> = line.split("\",\"").collect();
                cols.len() >= 2 && cols[1].trim_matches('"').trim() == pid.to_string()
            })
        }).unwrap_or(false);
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

pub fn read_pid() -> Option<u32> {
    std::fs::read_to_string(config::pid_path())
        .ok()
        .and_then(|s| s.trim().parse().ok())
}

pub fn spawn_daemon_exe(exe: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("run");
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP: detach from the caller console so `agentlink start` returns immediately.
        cmd.creation_flags(0x00000008 | 0x00000200);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("启动守护进程失败: {}", e))
}

pub fn spawn_daemon() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = if cfg!(windows) {
        let s = exe.to_string_lossy();
        s.strip_prefix(r"\\?\").map(std::path::PathBuf::from).unwrap_or(exe)
    } else {
        exe
    };
    spawn_daemon_exe(&exe)
}

fn parse_rate(input: &str) -> Result<f64, String> {
    let s = input.trim().to_ascii_lowercase();
    if s.is_empty() || s == "max" || s == "unlimited" || s == "0" || s == "不限速" {
        return Ok(0.0);
    }
    if let Some(v) = s.strip_suffix("mbps").or_else(|| s.strip_suffix("mb/s")).or_else(|| s.strip_suffix('m')) {
        let n: f64 = v.trim().parse().map_err(|_| "带宽格式无效，例如 10mbps 或 max".to_string())?;
        if n <= 0.0 || n > 100_000.0 {
            return Err("带宽上限需大于 0".to_string());
        }
        return Ok(n);
    }
    if let Some(v) = s.strip_suffix("kbps") {
        let n: f64 = v.trim().parse().map_err(|_| "带宽格式无效".to_string())?;
        if n <= 0.0 {
            return Err("带宽上限需大于 0".to_string());
        }
        return Ok((n / 1000.0 * 1000.0).round() / 1000.0);
    }
    let n: f64 = s.parse().map_err(|_| "带宽格式无效，例如 10mbps 或 max".to_string())?;
    if n <= 0.0 {
        return Err("带宽上限需大于 0".to_string());
    }
    Ok(n)
}

pub fn print_api_error(status: u16, body: &Value) -> String {
    let code = body.get("error").and_then(|v| v.as_str()).unwrap_or("ERROR");
    let msg = body.get("message").and_then(|v| v.as_str()).unwrap_or("请求失败");
    if code == "ACCOUNT_BANNED" {
        let admin_email = body.get("admin_email").and_then(|v| v.as_str()).unwrap_or("管理员");
        let reason = body.get("reason").and_then(|v| v.as_str());
        let until = body.get("banned_until").and_then(|v| v.as_str());
        crate::daemon::print_banned(admin_email, reason, until);
        return format!("ACCOUNT_BANNED: {}", msg);
    }
    match code {
        "ACL_CLIENT_REQUIRED" => format!("[{} {}] {}：目标设备已开启白名单，请在本机部署并配置 AgentLink CLI 后通过 agentlink exec 调用", status, code, msg),
        "ACL_KEY_DENIED" => format!("[{} {}] {}：当前调用端 Key 不在目标设备允许列表，或签名校验失败", status, code, msg),
        "ACL_SIGNATURE_EXPIRED" => format!("[{} {}] {}：请检查本机时间同步", status, code, msg),
        "DEVICE_OFFLINE" => format!("[{} {}] {}：目标设备当前离线", status, code, msg),
        "INVALID_KEY" => format!("[{} {}] {}：请检查目标 Key 是否为最新", status, code, msg),
        "TARGET_NOT_FOUND" => format!("[{} {}] {}：请运行 agentlink devices 查看同账号可用设备", status, code, msg),
        "TARGET_AMBIGUOUS" => format!("[{} {}] {}：请使用完整 key_id 或设备备注作为 --target", status, code, msg),
        _ => format!("[{} {}] {}", status, code, msg),
    }
}

// ---------------------------------------------------------------------------
// setup
// ---------------------------------------------------------------------------

pub struct SetupOpts {
    pub server: Option<String>,
    pub key: Option<String>,
    pub yes: bool,
    pub relay: Option<bool>,
    pub limit: Option<String>,
}

pub async fn cmd_setup(opts: SetupOpts) -> Result<(), String> {
    config::ensure_home().map_err(|e| e.to_string())?;
    let mut cfg = config::load_config();
    // Explicit --yes accepts the defaults, including the recommended autostart.
    let interactive = !opts.yes;
    println!("\n  AgentLink 可视化安装向导");
    println!("  ────────────────────────────────────────────");

    let server = match opts.server.clone() {
        Some(s) => s,
        None => {
            let s: String = Input::new()
                .with_prompt("控制面服务器地址")
                .default(cfg.server_url.clone())
                .interact_text()
                .map_err(|e| e.to_string())?;
            s.trim().to_string()
        }
    };
    if server.is_empty() {
        return Err("服务器地址不能为空".into());
    }
    cfg.server_url = server.trim_end_matches('/').to_string();

    let key = match opts.key.clone() {
        Some(k) => k.trim().to_string(),
        None => {
            let k: String = Input::new()
                .with_prompt("Device Key（在控制台「设备与 Key」中生成，格式 al_live_...）")
                .interact_text()
                .map_err(|e| e.to_string())?;
            k.trim().to_string()
        }
    };
    if key.is_empty() {
        return Err("Key 不能为空".into());
    }
    cfg.key = key;

    // Load or generate identity keys
    let identity = if !cfg.ed25519_secret.is_empty() && !cfg.x25519_secret.is_empty() {
        CryptoIdentity::from_config(&cfg.ed25519_secret, &cfg.x25519_secret)?
    } else {
        let id = CryptoIdentity::generate();
        cfg.ed25519_secret = id.ed_b64();
        cfg.x25519_secret = id.x_b64();
        id
    };
    cfg.machine_fingerprint = sysproc::machine_fingerprint();

    // Connectivity test
    let client = sysproc::build_http_client(&cfg);
    let base = config::server_http_base(&cfg);
    let health = client.get(format!("{}/healthz", base)).send().await;
    match &health {
        Ok(r) if r.status().is_success() => println!("  [✓] 控制面连通性正常: {}", base),
        Ok(r) => return Err(format!("控制面返回 HTTP {}，请检查服务地址", r.status())),
        Err(e) => return Err(format!("无法连接控制面 {}: {}", base, e)),
    }

    // Verify key & bind device
    let payload = sysproc::device_payload(&cfg, &identity);
    let resp = client
        .post(format!("{}/api/v1/devices/bind", base))
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("绑定请求失败: {}", e))?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(json!({}));
    if !status.is_success() {
        let err = print_api_error(status.as_u16(), &body);
        return Err(format!("Key 校验失败: {}", err));
    }
    cfg.device_id = body.get("device_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    println!("  [✓] Key 校验通过，设备已绑定（严格 1:1）: {}", cfg.device_id);
    println!("      设备类型: {} · 系统: {}", sysproc::detect_device_type(), sysproc::os_info());
    println!("      本机内网 IP: {} · NAT 类型: {}", sysproc::local_ip(), sysproc::detect_nat_type());

    let nat = sysproc::detect_nat_type();
    let allow_relay = body.get("allow_relay").and_then(|v| v.as_bool()).unwrap_or(true);
    if !allow_relay {
        println!("  [i] 当前用户类型不允许开启中继贡献");
        cfg.relay_enabled = false;
    } else {
        let relay_choice = match opts.relay {
            Some(b) => b,
            None if interactive => {
                let prompt = if nat == "public" {
                    "检测到您的电脑处于公网可达环境，是否愿意贡献闲置带宽成为中继节点？（可参与官网贡献值排行榜，提升社区中继覆盖）"
                } else {
                    "检测到本机处于 NAT 环境。是否愿意贡献闲置带宽成为社区中继节点？（可参与贡献值排行榜；可随时用 agentlink relay disable 关闭）"
                };
                Confirm::new().with_prompt(prompt).default(false).interact().map_err(|e| e.to_string())?
            }
            None => false,
        };
        if relay_choice {
            cfg.relay_enabled = true;
            if let Some(limit) = &opts.limit {
                cfg.relay_limit_mbps = parse_rate(limit)?;
            } else if interactive {
                let name: String = Input::new()
                    .with_prompt("自定义中继节点名称（2–32 字符，可留空自动命名）")
                    .allow_empty(true)
                    .default(cfg.relay_node_name.clone())
                    .interact_text()
                    .map_err(|e| e.to_string())?;
                cfg.relay_node_name = name.trim().to_string();
                let limit: String = Input::new()
                    .with_prompt("贡献带宽上限（如 10mbps，留空表示不限速）")
                    .allow_empty(true)
                    .default(if cfg.relay_limit_mbps > 0.0 { format!("{}mbps", cfg.relay_limit_mbps) } else { String::new() })
                    .interact_text()
                    .map_err(|e| e.to_string())?;
                cfg.relay_limit_mbps = parse_rate(&limit)?;
            }
        } else {
            cfg.relay_enabled = false;
        }
    }

    // Autostart (non-interactive mode skips registry/system service changes by default)
    let autostart = if interactive {
        Confirm::new()
            .with_prompt("是否启用开机自启与后台保活？（推荐开启）")
            .default(true)
            .interact()
            .map_err(|e| e.to_string())?
    } else {
        cfg.autostart
    };
    cfg.autostart = autostart;
    if autostart {
        match crate::autostart::apply(autostart) {
            Ok(msg) => println!("  [✓] 开机自启: {}", msg),
            Err(e) => println!("  [!] 开机自启注册失败: {}", e),
        }
    } else {
        println!("  [i] 开机自启: 未启用（交互式安装向导默认推荐开启，或在本地面板中开启）");
    }

    config::save_config(&cfg)?;
    println!("  ────────────────────────────────────────────");
    println!("  [✓] 配置已保存: {}", config::config_path().display());
    println!("  [✓] Key: {}", config::mask_key(&cfg.key));
    println!("  [✓] 设备指纹: {}…", &cfg.machine_fingerprint[..16.min(cfg.machine_fingerprint.len())]);
    println!("  [✓] 公钥: {}…", &identity.verify_b64()[..16.min(identity.verify_b64().len())]);
    println!("  [✓] 中继贡献: {}", if cfg.relay_enabled { format!("已开启，上限 {}", if cfg.relay_limit_mbps > 0.0 { format!("{} Mbps", cfg.relay_limit_mbps) } else { "不限速".into() }) } else { "未开启".into() });
    println!("  [✓] 自动更新: {}", if cfg.auto_update { "已开启（后台自动检查并安装新版本）" } else { "已关闭" });
    // Show other same-account machines this newly bound device may operate right away.
    if let Ok(data) = crate::targets::fetch_devices(&cfg, &identity).await {
        let devices = data.get("devices").and_then(Value::as_array).cloned().unwrap_or_default();
        let allowed_remote: Vec<&Value> = devices
            .iter()
            .filter(|d| {
                !d.get("is_self").and_then(Value::as_bool).unwrap_or(false)
                    && d.get("allowed").and_then(Value::as_bool).unwrap_or(false)
            })
            .collect();
        if allowed_remote.is_empty() {
            println!("  [i] 同账号可操作设备: 暂无其他已允许的机器（可在控制台添加设备并配置 ACL）");
        } else {
            let names: Vec<String> = allowed_remote
                .iter()
                .map(|d| {
                    format!(
                        "{}{}",
                        d.get("name").and_then(Value::as_str).unwrap_or("未命名设备"),
                        if d.get("online").and_then(Value::as_bool).unwrap_or(false) { " [在线]" } else { " [离线]" }
                    )
                })
                .collect();
            println!("  [✓] 同账号可操作设备: {} 台 — {}", allowed_remote.len(), names.join("、"));
        }
    }
    println!("\n  下一步:");
    println!("    agentlink start          启动后台守护进程");
    println!("    agentlink devices        查看同账号允许操作的机器");
    println!("    agentlink exec --cmd \"...\"  向同账号在线设备执行命令（多台时加 --target）");
    println!("    agentlink panel --open   打开本地管理面板 (http://127.0.0.1:{})", cfg.panel_port);
    println!("    agentlink status         查看设备在线状态与公告\n");
    Ok(())
}

// ---------------------------------------------------------------------------
// start / stop / status / run
// ---------------------------------------------------------------------------

pub fn cmd_start() -> Result<(), String> {
    let cfg = config::load_config();
    if cfg.key.is_empty() || cfg.ed25519_secret.is_empty() {
        return Err("尚未初始化，请先运行 agentlink setup".into());
    }
    config::ensure_home().map_err(|e| e.to_string())?;
    if let Some(pid) = crate::update::running_daemon_pid() {
        println!("AgentLink 守护进程已在运行 (PID {})", pid);
        return Ok(());
    }
    spawn_daemon()?;
    let mut started = None;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(200));
        if let Some(pid) = read_pid() {
            if pid_alive(pid) {
                started = Some(pid);
                break;
            }
        }
    }
    match started {
        Some(pid) => {
            println!("AgentLink 守护进程已启动 (PID {})", pid);
            println!("本地管理面板: http://127.0.0.1:{}/  （使用 agentlink panel --open 自动携带令牌打开）", cfg.panel_port);
            println!("查看状态: agentlink status    查看日志: agentlink logs -n 50");
        }
        None => println!("已尝试启动守护进程，但未能确认 PID；请稍后运行 agentlink status 或 agentlink logs 查看日志"),
    }
    Ok(())
}

pub fn cmd_stop() -> Result<(), String> {
    let Some(pid) = crate::update::running_daemon_pid() else {
        let _ = std::fs::remove_file(config::pid_path());
        println!("AgentLink 守护进程未在运行");
        return Ok(());
    };
    #[cfg(target_os = "windows")]
    {
        let output = std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).output().map_err(|e| format!("停止进程失败: {}", e))?;
        if !output.status.success() {
            return Err(format!("停止进程失败 (PID {}): {}", pid, String::from_utf8_lossy(&output.stderr).trim()));
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("kill").args([&pid.to_string()]).status();
    }
    for _ in 0..30 {
        if !pid_alive(pid) { break; }
        std::thread::sleep(Duration::from_millis(100));
    }
    if pid_alive(pid) {
        return Err(format!("进程 {} 尚未退出，请检查权限或手动结束后重试", pid));
    }
    let _ = std::fs::remove_file(config::pid_path());
    println!("AgentLink 守护进程已停止 (PID {})", pid);
    Ok(())
}

pub async fn cmd_status(target: Option<String>) -> Result<(), String> {
    let cfg = config::load_config();
    if cfg.key.is_empty() {
        return Err("尚未初始化，请先运行 agentlink setup".into());
    }
    if let Some(selector) = target {
        if cfg.ed25519_secret.is_empty() {
            return Err("尚未初始化调用端身份，请先运行 agentlink setup".into());
        }
        let identity = CryptoIdentity::from_config(&cfg.ed25519_secret, &cfg.x25519_secret)?;
        let target = crate::targets::resolve_target(&cfg, &identity, Some(&selector)).await?;
        let body = crate::targets::status_target(&cfg, &identity, &target).await?;
        let device = body.get("device");
        let online = body.get("online").and_then(Value::as_bool).unwrap_or(false);
        println!("\n  AgentLink 目标设备状态");
        println!("  ────────────────────────────────────────────");
        println!("  目标设备    : {}", target.display_name());
        println!("  在线状态    : {}", if online { "在线" } else { "离线" });
        println!("  ACL 模式    : {}", body.get("acl_mode").and_then(Value::as_str).unwrap_or("unknown"));
        if let Some(d) = device.filter(|d| !d.is_null()) {
            println!("  主机名      : {}", d.get("hostname").and_then(Value::as_str).unwrap_or("-"));
            println!("  设备类型    : {}", d.get("device_type").and_then(Value::as_str).unwrap_or("-"));
            println!("  操作系统    : {}", d.get("os_info").and_then(Value::as_str).unwrap_or("-"));
            println!("  链路类型    : {}", d.get("current_route").and_then(Value::as_str).unwrap_or("-"));
            println!("  最后心跳    : {}", d.get("last_seen_at").and_then(Value::as_str).unwrap_or("-"));
        }
        println!("  ────────────────────────────────────────────\n");
        return Ok(());
    }
    println!("\n  AgentLink 状态");
    println!("  ────────────────────────────────────────────");
    println!("  服务地址    : {}", cfg.server_url);
    println!("  Device Key  : {}", config::mask_key(&cfg.key));
    println!("  设备 ID     : {}", if cfg.device_id.is_empty() { "-" } else { &cfg.device_id });
    let running = read_pid().filter(|p| pid_alive(*p));
    match running {
        Some(pid) => println!("  守护进程    : 运行中 (PID {})", pid),
        None => println!("  守护进程    : 未运行"),
    }
    println!("  本地面板    : http://127.0.0.1:{}/", cfg.panel_port);
    println!("  网络模式    : 本机直连");
    println!("  中继贡献    : {}", if cfg.relay_enabled { format!("开启 · 上限 {}", if cfg.relay_limit_mbps > 0.0 { format!("{} Mbps", cfg.relay_limit_mbps) } else { "不限速".into() }) } else { "关闭".into() });
    println!("  开机自启    : {}", if cfg.autostart { "已启用" } else { "未启用" });
    println!("  自动更新    : {}", if cfg.auto_update { "已开启" } else { "已关闭" });

    let client = sysproc::build_http_client(&cfg);
    let base = config::server_http_base(&cfg);
    let url = format!("{}/api/v1/agent/status", base);
    match client.get(&url).header("X-Agent-Key", &cfg.key).send().await {
        Ok(resp) => {
            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(json!({}));
            if !status.is_success() {
                let msg = print_api_error(status.as_u16(), &body);
                println!("  云端状态    : {}", msg);
                return Ok(());
            }
            let online = body.get("online").and_then(|v| v.as_bool()).unwrap_or(false);
            println!("  云端状态    : {}", if online { "在线" } else { "离线" });
            println!("  ACL 模式    : {}", body.get("acl_mode").and_then(|v| v.as_str()).unwrap_or("unknown"));
            if let Some(d) = body.get("device") {
                if !d.is_null() {
                    println!("  主机名      : {}", d.get("hostname").and_then(|v| v.as_str()).unwrap_or("-"));
                    println!("  链路类型    : {}", d.get("current_route").and_then(|v| v.as_str()).unwrap_or("-"));
                }
            }
        }
        Err(e) => println!("  云端状态    : 无法连接控制面 ({})", e),
    }
    println!("  ────────────────────────────────────────────\n");
    Ok(())
}

fn acquire_daemon_lock() -> Result<std::fs::File, Option<u32>> {
    let path = config::lock_path();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|_| None)?;
    match file.try_lock() {
        Ok(()) => {
            let _ = file.set_len(0);
            let _ = file.seek(SeekFrom::Start(0));
            let _ = write!(&file, "{}", std::process::id());
            let _ = file.flush();
            Ok(file)
        }
        Err(_) => {
            let pid = std::fs::read_to_string(&path).ok().and_then(|s| s.trim().parse::<u32>().ok());
            Err(pid)
        }
    }
}

pub async fn cmd_run() -> Result<(), String> {
    config::ensure_home().map_err(|e| e.to_string())?;
    let cfg = config::load_config();
    // Single-instance guard: a second daemon for the same AGENTLINK_HOME exits instead of fighting over
    // the panel port, pid file and encrypted device websocket.
    let _lock = match acquire_daemon_lock() {
        Ok(lock) => lock,
        Err(pid) => {
            match pid {
                Some(pid) => println!("AgentLink 守护进程已在运行 (PID {})，本次启动已退出", pid),
                None => println!("AgentLink 守护进程已在运行，本次启动已退出"),
            }
            return Ok(());
        }
    };
    crate::update::cleanup_stale_files();
    let ctx = Ctx::new(cfg, config::logs_dir());
    let pid = std::process::id();
    let _ = std::fs::write(config::pid_path(), pid.to_string());
    let res = crate::daemon::run_daemon(ctx).await;
    if read_pid() == Some(pid) {
        let _ = std::fs::remove_file(config::pid_path());
    }
    res
}

pub fn restart_after_exit(pid: u32) {
    crate::update::legacy_restart_after_exit(pid);
}

// ---------------------------------------------------------------------------
// logs
// ---------------------------------------------------------------------------

pub fn cmd_logs(follow: bool, lines: usize, category: Option<String>) {
    let logs_dir = config::logs_dir();
    let cats: Vec<String> = match category {
        Some(c) => vec![c],
        None => vec!["system".into()],
    };
    if !follow {
        for cat in &cats {
            let (_, entries) = crate::logs::read_logs(&logs_dir, cat, "", lines, 0);
            for e in entries.iter().rev() {
                println!("[{}] {}", cat, e);
            }
        }
        return;
    }
    let mut positions: Vec<(String, u64)> = Vec::new();
    for cat in &cats {
        let path = crate::logs::log_file_path(&logs_dir, cat);
        let len = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        positions.push((cat.clone(), len));
    }
    println!("正在跟踪本地日志（Ctrl+C 退出）…");
    loop {
        for (cat, pos) in positions.iter_mut() {
            let path = crate::logs::log_file_path(&logs_dir, cat);
            let Ok(mut file) = std::fs::File::open(&path) else { continue; };
            let len = file.metadata().map(|m| m.len()).unwrap_or(0);
            if len < *pos {
                *pos = 0;
            }
            if len > *pos {
                let _ = file.seek(SeekFrom::Start(*pos));
                let mut reader = BufReader::new(file);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    if !line.trim().is_empty() {
                        println!("[{}] {}", cat, line.trim());
                    }
                    line.clear();
                }
                *pos = len;
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

// ---------------------------------------------------------------------------
// relay
// ---------------------------------------------------------------------------

pub async fn cmd_relay_status() -> Result<(), String> {
    let cfg = config::load_config();
    if cfg.key.is_empty() {
        return Err("尚未初始化，请先运行 agentlink setup".into());
    }
    println!("\n  AgentLink 中继贡献状态");
    println!("  ────────────────────────────────────────────");
    println!("  本地配置    : {}", if cfg.relay_enabled { "已开启" } else { "已关闭" });
    println!("  贡献带宽上限: {}", if cfg.relay_limit_mbps > 0.0 { format!("{} Mbps", cfg.relay_limit_mbps) } else { "不限速".into() });
    println!("  节点名称    : {}", if cfg.relay_node_name.is_empty() { "(自动命名)" } else { &cfg.relay_node_name });
    let client = sysproc::build_http_client(&cfg);
    let url = format!("{}/api/v1/device/relay-status", config::server_http_base(&cfg));
    match client.get(&url).header("X-Agent-Key", &cfg.key).send().await {
        Ok(resp) => {
            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(json!({}));
            if !status.is_success() {
                println!("  云端节点    : {}", print_api_error(status.as_u16(), &body));
                return Ok(());
            }
            let node = body.get("node");
            match node {
                Some(n) if !n.is_null() => {
                    println!("  节点 ID     : {}", n.get("id").and_then(|v| v.as_str()).unwrap_or("-"));
                    println!("  节点名称    : {}", n.get("node_name").and_then(|v| v.as_str()).unwrap_or("-"));
                    println!("  部署地区    : {}, {}", n.get("region_city").and_then(|v| v.as_str()).unwrap_or("-"), n.get("region_country").and_then(|v| v.as_str()).unwrap_or("-"));
                    println!("  在线状态    : {} · 拥挤度 {}% ({})", n.get("status").and_then(|v| v.as_str()).unwrap_or("-"), n.get("congestion_level").and_then(|v| v.as_i64()).unwrap_or(0), n.get("congestion_label").and_then(|v| v.as_str()).unwrap_or("-"));
                    println!("  当前速率    : {} Mbps", n.get("measured_mbps").and_then(|v| v.as_f64()).unwrap_or(0.0));
                    println!("  区域稀缺系数: {} · 稳定性系数: {}", n.get("region_scarcity_factor").and_then(|v| v.as_f64()).unwrap_or(0.0), n.get("stability_factor").and_then(|v| v.as_f64()).unwrap_or(0.0));
                    println!("  今日贡献值  : {:.0}", n.get("today_contribution").and_then(|v| v.as_f64()).unwrap_or(0.0));
                    println!("  本月流量    : {}", human_bytes(n.get("month_valid_bytes").and_then(|v| v.as_i64()).unwrap_or(0)));
                    println!("  累计贡献值  : {:.0}", n.get("total_contribution").and_then(|v| v.as_f64()).unwrap_or(0.0));
                }
                _ => println!("  云端节点    : 尚未注册中继节点（启用后将自动注册）"),
            }
            if let Some(nearest) = body.get("nearest").and_then(|v| v.as_array()) {
                if !nearest.is_empty() {
                    println!("  就近推荐中继:");
                    for item in nearest.iter().take(3) {
                        println!("    - {} · {} {} · 拥挤度 {}% · 距离约 {:.0} km", item.get("node_name").and_then(|v| v.as_str()).unwrap_or("-"), item.get("region_city").and_then(|v| v.as_str()).unwrap_or(""), item.get("region_country").and_then(|v| v.as_str()).unwrap_or(""), item.get("congestion_level").and_then(|v| v.as_i64()).unwrap_or(0), item.get("distance_km").and_then(|v| v.as_f64()).unwrap_or(0.0));
                    }
                }
            }
            if let Some(f) = body.get("formula").and_then(|v| v.as_str()) {
                println!("  贡献值公式  : {}", f);
            }
        }
        Err(e) => println!("  云端节点    : 无法连接控制面 ({})", e),
    }
    println!("  ────────────────────────────────────────────\n");
    Ok(())
}

fn human_bytes(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    if b >= 1e12 {
        format!("{:.2} TB", b / 1e12)
    } else if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.2} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.1} KB", b / 1e3)
    } else {
        format!("{:.0} B", b)
    }
}

pub fn cmd_relay_limit(rate: &str) -> Result<(), String> {
    let mut cfg = config::load_config();
    let mbps = parse_rate(rate)?;
    cfg.relay_limit_mbps = mbps;
    config::save_config(&cfg)?;
    if mbps > 0.0 {
        println!("中继贡献带宽上限已设置为 {} Mbps（请执行 agentlink restart 使运行中的守护进程加载新配置）", mbps);
    } else {
        println!("中继贡献带宽上限已设置为不限速（使用网卡可用上限）");
    }
    Ok(())
}

pub async fn cmd_relay_toggle(enable: bool) -> Result<(), String> {
    let mut cfg = config::load_config();
    if cfg.key.is_empty() {
        return Err("尚未初始化，请先运行 agentlink setup".into());
    }
    if enable && cfg.relay_node_name.chars().count() > 0 && cfg.relay_node_name.chars().count() < 2 {
        return Err("节点名称需为 2–32 个字符".into());
    }
    if enable {
        crate::network::enable_relay(&mut cfg).await?;
    }
    cfg.relay_enabled = enable;
    config::save_config(&cfg)?;
    if enable {
        println!("公网入口验证通过，中继贡献已开启。守护进程将在约 10 秒内上报心跳");
        if read_pid().filter(|p| pid_alive(*p)).is_none() {
            println!("提示：守护进程当前未运行，请执行 agentlink start");
        }
    } else {
        println!("中继贡献已关闭");
    }
    Ok(())
}

pub fn cmd_relay_name(name: &str) -> Result<(), String> {
    let mut cfg = config::load_config();
    let n = name.trim();
    let count = n.chars().count();
    if count < 2 || count > 32 {
        return Err("节点名称长度需为 2–32 个字符".into());
    }
    cfg.relay_node_name = n.to_string();
    config::save_config(&cfg)?;
    println!("本地中继节点名称已设置为「{}」", n);
    Ok(())
}

// ---------------------------------------------------------------------------
// net
// ---------------------------------------------------------------------------

pub fn cmd_net_status() {
    let cfg = config::load_config();
    println!("\n  AgentLink 网络出口状态");
    println!("  ────────────────────────────────────────────");
    println!("  网络模式      : 本机直连（不使用系统代理）");
    println!("  本机内网 IP   : {}", sysproc::local_ip());
    println!("  NAT 类型      : {}", sysproc::detect_nat_type());
    if cfg.custom_public_host.is_empty() {
        println!("  公网映射入口  : 未配置");
    } else {
        println!("  公网映射入口  : {}:{} → 本地 {} ({}) {}", cfg.custom_public_host, cfg.custom_public_port, cfg.custom_local_port, cfg.custom_proto, if cfg.public_endpoint_verified { "[已验证]" } else { "[未验证]" });
    }
    println!("  ────────────────────────────────────────────\n");
}

pub fn cmd_net_mode(mode: &str, _proxy: Option<String>, _bind: Option<String>) -> Result<(), String> {
    let mut cfg = config::load_config();
    if mode != "direct" {
        return Err("当前版本固定使用本机直连，不再支持代理配置".into());
    }
    cfg.net_mode = mode.to_string();
    cfg.proxy_url.clear();
    cfg.bind_interface.clear();
    config::save_config(&cfg)?;
    println!("网络出口已设置为本机直连");
    Ok(())
}

pub async fn cmd_net_test() -> Result<(), String> {
    let cfg = config::load_config();
    let client = sysproc::build_http_client(&cfg);
    let base = config::server_http_base(&cfg);
    println!("\n  网络连通性自检 · 本机直连");
    println!("  ────────────────────────────────────────────");
    let t0 = std::time::Instant::now();
    match client.get(format!("{}/healthz", base)).send().await {
        Ok(r) => {
            let latency = t0.elapsed().as_millis();
            let http_status = r.status().as_u16();
            let body: Value = r.json().await.unwrap_or(json!({}));
            println!("  [✓] 控制面可达: {} (HTTP {}, {} ms, 在线设备 {})", base, http_status, latency, body.get("online_devices").and_then(|v| v.as_i64()).unwrap_or(0));
        }
        Err(e) => println!("  [✗] 控制面不可达: {} ({})", base, e),
    }
    // Optional exit IP check (best effort)
    if let Ok(r) = client.get("https://api.ipify.org").timeout(Duration::from_secs(4)).send().await {
        if let Ok(t) = r.text().await {
            println!("  [i] 当前公网出口 IP: {}", t.trim());
        }
    }
    if !cfg.key.is_empty() {
    match client.get(format!("{}/api/v1/agent/status", base)).header("X-Agent-Key", &cfg.key).send().await {
            Ok(r) => {
                let st = r.status();
                let body: Value = r.json().await.unwrap_or(json!({}));
                if st.is_success() {
                    println!("  [✓] 设备状态: {} · ACL {}", if body.get("online").and_then(|v| v.as_bool()).unwrap_or(false) { "在线" } else { "离线" }, body.get("acl_mode").and_then(|v| v.as_str()).unwrap_or("-"));
                } else {
                    println!("  [✗] 设备状态: {}", print_api_error(st.as_u16(), &body));
                }
            }
            Err(e) => println!("  [✗] 设备状态查询失败: {}", e),
        }
    }
    if !cfg.custom_public_host.is_empty() && cfg.custom_public_port > 0 {
        let addr = format!("{}:{}", cfg.custom_public_host, cfg.custom_public_port);
        let t0 = std::time::Instant::now();
        match tokio::time::timeout(Duration::from_secs(3), tokio::net::TcpStream::connect(&addr)).await {
            Ok(Ok(_)) => println!("  [✓] 自定义公网入口 {} 可达 ({} ms)", addr, t0.elapsed().as_millis()),
            Ok(Err(e)) => println!("  [✗] 自定义公网入口 {} 不可达: {}", addr, e),
            Err(_) => println!("  [✗] 自定义公网入口 {} 连接超时", addr),
        }
    }
    println!("  本机内网 IP: {} · NAT 类型: {}", sysproc::local_ip(), sysproc::detect_nat_type());
    println!("  ────────────────────────────────────────────\n");
    Ok(())
}

pub async fn cmd_public_endpoint(action: &str, host: Option<String>, external_port: Option<u16>, local_port: Option<u16>, proto: Option<String>) -> Result<(), String> {
    let mut cfg = config::load_config();
    if cfg.key.is_empty() {
        return Err("尚未初始化，请先运行 agentlink setup".into());
    }
    let client = sysproc::build_http_client(&cfg);
    let base = config::server_http_base(&cfg);
    match action {
        "set" | "verify" => {
            if action == "set" {
                let host = host.ok_or_else(|| "缺少 --host 参数".to_string())?;
                let host = host.trim().to_string();
                if host.is_empty() || host.len() > 253 || host.contains(char::is_whitespace) {
                    return Err("公网地址无效（支持 IPv4 / IPv6 / 域名）".into());
                }
                let ext = external_port.ok_or_else(|| "缺少 --external-port 参数".to_string())?;
                if ext == 0 {
                    return Err("公网映射端口不能为 0".into());
                }
                cfg.custom_public_host = host;
                cfg.custom_public_port = ext;
                cfg.custom_local_port = local_port.unwrap_or(cfg.relay_port);
                let p = proto.unwrap_or_else(|| "tcp".into());
                cfg.custom_proto = if p == "udp" || p == "both" { p } else { "tcp".into() };
                config::save_config(&cfg)?;
            }
            if cfg.custom_public_host.is_empty() || cfg.custom_public_port == 0 {
                return Err("尚未配置公网入口，请先执行 net public-endpoint set --host ... --external-port ...".into());
            }
            let message = crate::network::verify_endpoint(&mut cfg).await?;
            println!("[✓] {}", message);
            Ok(())
        }
        "clear" => {
            cfg.custom_public_host = String::new();
            cfg.custom_public_port = 0;
            cfg.custom_local_port = 0;
            cfg.public_endpoint_verified = false;
            config::save_config(&cfg)?;
            let _ = client
                .post(format!("{}/api/v1/devices/public-endpoint/clear", base))
                .header("X-Agent-Key", &cfg.key)
                .send()
                .await;
            println!("已清除自定义公网入口配置");
            Ok(())
        }
        _ => Err("用法: agentlink net public-endpoint <set|clear|verify> ...".into()),
    }
}

// ---------------------------------------------------------------------------
// devices / exec
// ---------------------------------------------------------------------------

pub async fn cmd_devices(json_out: bool) -> Result<(), String> {
    let cfg = config::load_config();
    if cfg.key.is_empty() || cfg.ed25519_secret.is_empty() {
        return Err("尚未初始化，请先运行 agentlink setup".into());
    }
    let identity = CryptoIdentity::from_config(&cfg.ed25519_secret, &cfg.x25519_secret)?;
    let data = crate::targets::fetch_devices(&cfg, &identity).await?;
    if json_out {
        println!("{}", serde_json::to_string_pretty(&data).unwrap_or_else(|_| "{}".into()));
        return Ok(());
    }
    let devices = data.get("devices").and_then(Value::as_array).cloned().unwrap_or_default();
    let caller = data.get("caller").cloned().unwrap_or(json!({}));
    println!("\n  AgentLink 同账号设备（当前设备: {}）", caller.get("hostname").and_then(Value::as_str).unwrap_or(&cfg.device_id));
    println!("  ────────────────────────────────────────────────────────────────────────────────");
    println!("  {:<4} {:<20} {:<18} {:<10} {:<10} {}", "#", "名称 / 主机名", "Key ID", "在线", "可操作", "ACL");
    let mut allowed_online = 0usize;
    let mut allowed_total = 0usize;
    for (i, d) in devices.iter().enumerate() {
        let name = d.get("name").and_then(Value::as_str).unwrap_or("-");
        let host = d.get("hostname").and_then(Value::as_str).unwrap_or("");
        let key_id = d.get("key_id").and_then(Value::as_str).unwrap_or("-");
        let online = d.get("online").and_then(Value::as_bool).unwrap_or(false);
        let allowed = d.get("allowed").and_then(Value::as_bool).unwrap_or(false);
        let is_self = d.get("is_self").and_then(Value::as_bool).unwrap_or(false);
        let acl = d.get("acl_mode").and_then(Value::as_str).unwrap_or("-");
        let display = if is_self {
            format!("{} (本机)", name)
        } else if host.is_empty() || host == name {
            name.to_string()
        } else {
            format!("{} / {}", name, host)
        };
        let allowed_text = if is_self {
            "本机".to_string()
        } else if allowed && online {
            allowed_online += 1;
            allowed_total += 1;
            "允许".to_string()
        } else if allowed {
            allowed_total += 1;
            "允许·离线".to_string()
        } else {
            "未授权".to_string()
        };
        println!(
            "  {:<4} {:<20} {:<18} {:<10} {:<10} {}",
            i + 1,
            display,
            key_id,
            if online { "在线" } else { "离线" },
            allowed_text,
            if acl == "allow_list" { "白名单" } else { "允许全部" }
        );
    }
    println!("  ────────────────────────────────────────────────────────────────────────────────");
    println!(
        "  共 {} 台设备 · 允许当前设备操作 {} 台（在线 {} 台） · 自动更新: {}",
        devices.len(),
        allowed_total,
        allowed_online,
        if cfg.auto_update { "已开启" } else { "已关闭" }
    );
    println!("  远程执行: agentlink exec --target <名称|Key ID> --cmd \"<命令>\"（仅一台在线可用时可省略 --target）\n");
    Ok(())
}

pub async fn cmd_exec(target: Option<String>, cmd: String, cwd: Option<String>, timeout: Option<i64>) -> Result<(), String> {
    let cfg = config::load_config();
    if cfg.key.is_empty() || cfg.ed25519_secret.is_empty() {
        return Err("尚未初始化，请先运行 agentlink setup".into());
    }
    let identity = CryptoIdentity::from_config(&cfg.ed25519_secret, &cfg.x25519_secret)?;
    let resolved = crate::targets::resolve_target(&cfg, &identity, target.as_deref()).await?;
    let timeout_sec = timeout.unwrap_or(60);
    let (status, v) = crate::targets::exec_target(&cfg, &identity, &resolved, &cmd, cwd.as_deref(), timeout_sec).await?;
    if !(200..300).contains(&status) {
        let msg = print_api_error(status, &v);
        crate::logs::acl(&config::logs_dir(), cfg.log_max_mb, json!({
            "event": "exec_blocked",
            "status": status,
            "error": v.get("error"),
            "target": resolved.masked(),
            "message": v.get("message"),
        }));
        return Err(msg);
    }
    let stdout = v.get("stdout").and_then(|x| x.as_str()).unwrap_or("");
    let stderr = v.get("stderr").and_then(|x| x.as_str()).unwrap_or("");
    let exit_code = v.get("exit_code").and_then(|x| x.as_i64()).unwrap_or(-1);
    let route = v.get("route").and_then(|x| x.as_str()).unwrap_or("relay");
    let duration_ms = v.get("duration_ms").and_then(|x| x.as_i64()).unwrap_or(0);
    let request_id = v.get("request_id").and_then(|x| x.as_str()).unwrap_or("");
    print!("{}", stdout);
    if !stderr.is_empty() {
        eprint!("{}", stderr);
    }
    let _ = std::io::stdout().flush();
    eprintln!("[agentlink] target={} route={} exit_code={} duration={}ms request_id={}", resolved.masked(), route, exit_code, duration_ms, request_id);
    crate::logs::shell(&config::logs_dir(), cfg.log_max_mb, json!({
        "event": "exec_remote",
        "request_id": request_id,
        "target": resolved.masked(),
        "command": if cmd.chars().count() > 300 { cmd.chars().take(300).collect::<String>() } else { cmd.clone() },
        "exit_code": exit_code,
        "route": route,
        "duration_ms": duration_ms,
    }));
    if exit_code != 0 {
        std::process::exit(exit_code as i32);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// panel / update
// ---------------------------------------------------------------------------

pub fn cmd_panel(open: bool, port: Option<u16>) -> Result<(), String> {
    let cfg = config::load_config();
    if cfg.key.is_empty() {
        return Err("尚未初始化，请先运行 agentlink setup".into());
    }
    config::ensure_home().map_err(|e| e.to_string())?;
    let running = read_pid().filter(|p| pid_alive(*p));
    if running.is_none() {
        println!("守护进程未运行，正在启动…");
        spawn_daemon()?;
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(200));
            if let Some(pid) = read_pid() {
                if pid_alive(pid) {
                    break;
                }
            }
        }
    }
    let port = port.unwrap_or(cfg.panel_port);
    let url = format!("http://127.0.0.1:{}/?token={}", port, cfg.local_panel_token);
    println!("AgentLink 本地管理面板: {}", url);
    println!("（仅监听 127.0.0.1，令牌仅保存在本机配置中）");
    if open {
        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("cmd").args(["/C", "start", "", &url]).spawn();
        }
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("open").arg(&url).spawn();
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let _ = std::process::Command::new("xdg-open").arg(&url).spawn();
        }
    }
    Ok(())
}

pub struct UpdateOpts {
    pub check: bool,
    pub auto: Option<String>,
}

pub async fn cmd_update(opts: UpdateOpts) -> Result<(), String> {
    let mut cfg = config::load_config();
    if let Some(auto) = opts.auto {
        let enable = match auto.trim().to_ascii_lowercase().as_str() {
            "on" | "true" | "1" | "enable" | "开启" => true,
            "off" | "false" | "0" | "disable" | "关闭" => false,
            _ => return Err("用法: agentlink update --auto <on|off>".into()),
        };
        cfg.auto_update = enable;
        config::save_config(&cfg)?;
        println!(
            "自动更新已{}（守护进程将按周期自动检查并安装新版本{}）",
            if enable { "开启" } else { "关闭" },
            if enable { "；正在运行的守护进程将在下一轮检查时生效" } else { "" }
        );
        return Ok(());
    }
    let release = crate::update::check(&cfg).await?;
    let latest_display = if release.latest.is_empty() { "-".to_string() } else { release.latest.clone() };
    println!("当前版本: v{} · 最新版本: v{}", release.current, latest_display);
    if opts.check {
        if release.available {
            println!("发现新版本 v{}", release.latest);
            if !release.download_url.is_empty() {
                println!("下载地址: {}", release.download_url);
            }
        } else {
            println!("已是最新版本，无需更新");
        }
        return Ok(());
    }
    if !release.available {
        println!("已是最新版本，无需更新");
        return Ok(());
    }
    println!("正在下载并校验 v{} …", release.latest);
    if !release.download_url.is_empty() {
        println!("下载地址: {}", release.download_url);
    }
    let result = crate::update::install(&cfg, &release, crate::update::UpdateOrigin::Cli).await?;
    if result.restarted {
        println!("[✓] 更新已安装为 v{}，守护进程已使用新版本重启", result.version);
    } else {
        println!("[✓] 更新已安装为 v{}（守护进程未在运行，可执行 agentlink start 启动）", result.version);
    }
    Ok(())
}
