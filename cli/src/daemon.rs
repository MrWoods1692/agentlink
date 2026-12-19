use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;
use sysinfo::{Disks, Networks, System};
use tokio::io::AsyncReadExt;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use crate::config::{self, b64d, b64e};
use crate::ctx::{Ctx, DeviceLink, WsCrypto};
use crate::crypto::{derive_ws_key, Identity};
use crate::proc as sysproc;

const MAX_OUTPUT_BYTES: usize = 256 * 1024;

pub type PtySessions = Arc<std::sync::Mutex<HashMap<String, mpsc::UnboundedSender<PtyCmd>>>>;

pub enum PtyCmd {
    Input(Vec<u8>),
    Resize(u16, u16),
    Close,
}

pub fn print_banned(admin_email: &str, reason: Option<&str>, banned_until: Option<&str>) {
    let mut msg = format!(
        "\n[AgentLink] 您的账号已被管理员封禁，CLI 已停止连接。\n如需申请解封，请联系管理员邮箱：{}\n",
        admin_email
    );
    if let Some(r) = reason {
        if !r.is_empty() {
            msg.push_str(&format!("封禁原因：{}\n", r));
        }
    }
    if let Some(u) = banned_until {
        if !u.is_empty() {
            msg.push_str(&format!("解封时间：{}\n", u));
        }
    }
    eprintln!("{}", msg);
}

pub async fn run_daemon(ctx: Arc<Ctx>) -> Result<(), String> {
    let cfg = ctx.snapshot().await;
    if cfg.key.is_empty() || cfg.ed25519_secret.is_empty() {
        return Err("尚未完成初始化，请先运行 agentlink setup".to_string());
    }
    let identity = Identity::from_config(&cfg.ed25519_secret, &cfg.x25519_secret)?;
    crate::logs::prune_old(&ctx.logs_dir, cfg.log_retention_days);
    crate::logs::system(&ctx.logs_dir, cfg.log_max_mb, json!({"event": "daemon_start", "pid": std::process::id(), "version": env!("CARGO_PKG_VERSION")}));

    // local panel
    let panel_ctx = ctx.clone();
    let panel_port = cfg.panel_port;
    tokio::spawn(async move {
        if let Err(e) = crate::panel::serve_panel(panel_ctx, panel_port).await {
            eprintln!("[AgentLink] 本地管理面板启动失败: {}", e);
        }
    });
    // relay heartbeat loop
    tokio::spawn(relay_loop(ctx.clone()));

    let mut backoff_secs = 3u64;
    loop {
        let cfg = ctx.snapshot().await;
        if cfg.key.is_empty() {
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        }
        let identity = match Identity::from_config(&cfg.ed25519_secret, &cfg.x25519_secret) {
            Ok(i) => i,
            Err(e) => {
                eprintln!("[AgentLink] 身份密钥错误: {}", e);
                tokio::time::sleep(Duration::from_secs(30)).await;
                continue;
            }
        };
        let ts = chrono::Utc::now().timestamp();
        let mut nonce_bytes = [0u8; 16];
        rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut nonce_bytes);
        let nonce = hex::encode(nonce_bytes);
        let sig = identity.sign_b64(format!("ws:{}:{}", ts, nonce).as_bytes());
        let url = format!(
            "{}/ws/device?key={}&ts={}&nonce={}&sig={}",
            config::server_ws_base(&cfg),
            urlencoding::encode(&cfg.key),
            ts,
            nonce,
            urlencoding::encode(&sig)
        );
        match tokio_tungstenite::connect_async(&url).await {
            Ok((ws, _)) => {
                backoff_secs = 3;
                crate::logs::system(&ctx.logs_dir, cfg.log_max_mb, json!({"event": "ws_connected", "server": cfg.server_url}));
                let outcome = handle_ws(ctx.clone(), ws, identity).await;
                match outcome {
                    Disconnect::Banned { admin_email, reason, until } => {
                        print_banned(&admin_email, reason.as_deref(), until.as_deref());
                        crate::logs::system(&ctx.logs_dir, cfg.log_max_mb, json!({"event": "account_banned", "admin_email": admin_email, "reason": reason, "banned_until": until}));
                        tokio::time::sleep(Duration::from_secs(300)).await;
                    }
                    Disconnect::Kicked(reason) => {
                        if reason == "account_restricted" || reason == "banned" {
                            let server = config::server_http_base(&cfg);
                            let client = sysproc::build_http_client(&cfg);
                            let mut admin_email = String::new();
                            if let Ok(resp) = client
                                .get(format!("{}/api/v1/agent/status?key={}", server, urlencoding::encode(&cfg.key)))
                                .send()
                                .await
                            {
                                if let Ok(v) = resp.json::<Value>().await {
                                    admin_email = v.get("admin_email").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                }
                            }
                            if admin_email.is_empty() {
                                admin_email = "管理员".to_string();
                            }
                            print_banned(&admin_email, None, None);
                            crate::logs::system(&ctx.logs_dir, cfg.log_max_mb, json!({"event": "connection_kicked", "reason": reason}));
                            tokio::time::sleep(Duration::from_secs(300)).await;
                        } else {
                            crate::logs::system(&ctx.logs_dir, cfg.log_max_mb, json!({"event": "connection_kicked", "reason": reason}));
                            tokio::time::sleep(Duration::from_secs(3)).await;
                        }
                    }
                    Disconnect::Normal => {
                        crate::logs::system(&ctx.logs_dir, cfg.log_max_mb, json!({"event": "ws_disconnected"}));
                        tokio::time::sleep(Duration::from_secs(3)).await;
                    }
                }
            }
            Err(tokio_tungstenite::tungstenite::Error::Http(resp)) => {
                let status = resp.status();
                let body = resp.body().as_ref().map(|b| String::from_utf8_lossy(b).to_string()).unwrap_or_default();
                let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                let err_code = parsed.get("error").and_then(|v| v.as_str()).unwrap_or("");
                if err_code == "ACCOUNT_BANNED" {
                    let admin_email = parsed.get("admin_email").and_then(|v| v.as_str()).unwrap_or("管理员").to_string();
                    let reason = parsed.get("reason").and_then(|v| v.as_str()).map(|s| s.to_string());
                    let until = parsed.get("banned_until").and_then(|v| v.as_str()).map(|s| s.to_string());
                    print_banned(&admin_email, reason.as_deref(), until.as_deref());
                    crate::logs::system(&ctx.logs_dir, cfg.log_max_mb, json!({"event": "account_banned", "admin_email": admin_email, "reason": reason, "banned_until": until}));
                    tokio::time::sleep(Duration::from_secs(300)).await;
                } else {
                    let msg = parsed.get("message").and_then(|v| v.as_str()).unwrap_or("连接被拒绝");
                    crate::logs::system(&ctx.logs_dir, cfg.log_max_mb, json!({"event": "ws_rejected", "status": status.as_u16(), "error": err_code, "message": msg}));
                    tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                    backoff_secs = (backoff_secs * 2).min(30);
                }
            }
            Err(e) => {
                crate::logs::system(&ctx.logs_dir, cfg.log_max_mb, json!({"event": "ws_connect_failed", "error": e.to_string()}));
                tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
                backoff_secs = (backoff_secs * 2).min(30);
            }
        }
    }
}

enum Disconnect {
    Normal,
    Kicked(String),
    Banned { admin_email: String, reason: Option<String>, until: Option<String> },
}

async fn handle_ws(
    ctx: Arc<Ctx>,
    ws: tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    identity: Identity,
) -> Disconnect {
    let (mut sink, mut stream) = ws.split();
    // 1. hello (plaintext)
    let hello_text = match tokio::time::timeout(Duration::from_secs(10), stream.next()).await {
        Ok(Some(Ok(Message::Text(t)))) => t.to_string(),
        _ => return Disconnect::Normal,
    };
    let hello: Value = match serde_json::from_str(&hello_text) {
        Ok(v) => v,
        Err(_) => return Disconnect::Normal,
    };
    if hello.get("type").and_then(|v| v.as_str()) != Some("hello") {
        return Disconnect::Normal;
    }
    let session_id = hello.get("session_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let server_pub_b64 = hello.get("box_pub").and_then(|v| v.as_str()).unwrap_or("");
    let Some(server_pub_vec) = b64d(server_pub_b64) else { return Disconnect::Normal; };
    let Ok(server_pub) = <[u8; 32]>::try_from(server_pub_vec) else { return Disconnect::Normal; };
    let key = derive_ws_key(&identity.box_secret, &server_pub, &session_id);
    let crypto = Arc::new(WsCrypto::new(key));
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let link = DeviceLink {
        crypto: crypto.clone(),
        tx: tx.clone(),
        send_lock: Arc::new(tokio::sync::Mutex::new(())),
    };
    // Writer task
    let writer = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if sink.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });
    // Heartbeat + telemetry task
    let tel_link = link.clone();
    let tel_cfg = ctx.snapshot().await;
    let telemetry = tokio::spawn(async move {
        let mut sys = System::new_all();
        sys.refresh_all();
        let spec = sysproc::hw_spec(&sys);
        let osi = sysproc::os_info();
        let host = sysproc::hostname();
        let dtype = sysproc::detect_device_type();
        let mut disks = Disks::new_with_refreshed_list();
        let mut hb = tokio::time::interval(Duration::from_secs(5));
        let mut tel = tokio::time::interval(Duration::from_secs(4));
        loop {
            tokio::select! {
                _ = hb.tick() => {
                    if !tel_link.send_json(&json!({"type": "heartbeat"})).await {
                        break;
                    }
                }
                _ = tel.tick() => {
                    let metrics = sysproc::collect_metrics(&mut sys, &mut disks);
                    let msg = json!({
                        "type": "telemetry",
                        "metrics": metrics,
                        "hw_spec": spec,
                        "os_info": osi,
                        "hostname": host,
                        "device_type": dtype,
                    });
                    if !tel_link.send_json(&msg).await {
                        break;
                    }
                }
            }
        }
        let _ = tel_cfg;
    });

    let sessions: PtySessions = Arc::new(std::sync::Mutex::new(HashMap::new()));
    let outcome = loop {
        let msg = match stream.next().await {
            Some(Ok(m)) => m,
            _ => break Disconnect::Normal,
        };
        match msg {
            Message::Text(text) => {
                let Ok(env) = serde_json::from_str::<Value>(text.as_str()) else { continue; };
                if env.get("t").and_then(|v| v.as_str()) != Some("e") {
                    continue;
                }
                let n = env.get("n").and_then(|v| v.as_u64()).unwrap_or(u64::MAX);
                let Some(data) = env.get("d").and_then(|v| v.as_str()).and_then(b64d) else { continue; };
                let Some(pt) = crypto.open(n, &data) else {
                    crate::logs::system(&ctx.logs_dir, 100, json!({"event": "ws_decrypt_failed", "nonce": n}));
                    break Disconnect::Normal;
                };
                let Ok(value) = serde_json::from_slice::<Value>(&pt) else { continue; };
                let mtype = value.get("type").and_then(|v| v.as_str()).unwrap_or("");
                match mtype {
                    "exec_req" => {
                        let link = link.clone();
                        let ctx2 = ctx.clone();
                        let rid = value.get("request_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let command = value.get("command").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let cwd = value.get("cwd").and_then(|v| v.as_str()).map(|s| s.to_string());
                        let timeout = value.get("timeout_sec").and_then(|v| v.as_u64()).unwrap_or(60);
                        let mut env_map = HashMap::new();
                        if let Some(obj) = value.get("env").and_then(|v| v.as_object()) {
                            for (k, v) in obj {
                                if let Some(s) = v.as_str() {
                                    env_map.insert(k.clone(), s.to_string());
                                }
                            }
                        }
                        tokio::spawn(async move {
                            let started = std::time::Instant::now();
                            let (exit_code, stdout, stderr) = exec_command(command.clone(), cwd.clone(), timeout, env_map).await;
                            let duration_ms = started.elapsed().as_millis() as i64;
                            let cfg = ctx2.snapshot().await;
                            let mut preview = command.clone();
                            if preview.chars().count() > 500 {
                                preview = preview.chars().take(500).collect::<String>() + "…";
                            }
                            crate::logs::shell(&ctx2.logs_dir, cfg.log_max_mb, json!({
                                "event": "exec",
                                "request_id": rid,
                                "command": preview,
                                "cwd": cwd,
                                "exit_code": exit_code,
                                "duration_ms": duration_ms,
                                "stdout_bytes": stdout.len(),
                                "stderr_tail": stderr.chars().rev().take(200).collect::<String>().chars().rev().collect::<String>(),
                            }));
                            let resp = json!({
                                "type": "exec_res",
                                "request_id": rid,
                                "exit_code": exit_code,
                                "stdout": stdout,
                                "stderr": stderr,
                            });
                            link.send_json(&resp).await;
                        });
                    }
                    "logs_pull" => {
                        let link = link.clone();
                        let ctx2 = ctx.clone();
                        let rid = value.get("request_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let category = value.get("category").and_then(|v| v.as_str()).unwrap_or("shell").to_string();
                        let limit = value.get("limit").and_then(|v| v.as_u64()).unwrap_or(100) as usize;
                        let offset = value.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                        let query = value.get("query").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        tokio::spawn(async move {
                            let (total, entries) = crate::logs::read_logs(&ctx2.logs_dir, &category, &query, limit.min(500), offset);
                            let resp = json!({
                                "type": "logs_res",
                                "request_id": rid,
                                "ok": true,
                                "category": category,
                                "total": total,
                                "logs": entries,
                                "note": "日志由本地设备经 E2EE 通道实时拉取，平台不持久化全量 Shell 历史",
                            });
                            link.send_json(&resp).await;
                        });
                    }
                    "pty_open" => {
                        let sid = value.get("session_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        let cols = value.get("cols").and_then(|v| v.as_u64()).unwrap_or(100) as u16;
                        let rows = value.get("rows").and_then(|v| v.as_u64()).unwrap_or(30) as u16;
                        let link = link.clone();
                        let sessions = sessions.clone();
                        let ctx2 = ctx.clone();
                        tokio::spawn(async move {
                            spawn_pty(link, sessions, ctx2, sid, cols.clamp(20, 300), rows.clamp(5, 120)).await;
                        });
                    }
                    "pty_input" => {
                        let sid = value.get("session_id").and_then(|v| v.as_str()).unwrap_or("");
                        if let Some(tx) = sessions.lock().unwrap().get(sid) {
                            if let Some(bytes) = value.get("data").and_then(|v| v.as_str()).and_then(b64d) {
                                let _ = tx.send(PtyCmd::Input(bytes));
                            }
                        }
                    }
                    "pty_resize" => {
                        let sid = value.get("session_id").and_then(|v| v.as_str()).unwrap_or("");
                        if let Some(tx) = sessions.lock().unwrap().get(sid) {
                            let cols = value.get("cols").and_then(|v| v.as_u64()).unwrap_or(100) as u16;
                            let rows = value.get("rows").and_then(|v| v.as_u64()).unwrap_or(30) as u16;
                            let _ = tx.send(PtyCmd::Resize(cols, rows));
                        }
                    }
                    "pty_close" => {
                        let sid = value.get("session_id").and_then(|v| v.as_str()).unwrap_or("");
                        if let Some(tx) = sessions.lock().unwrap().get(sid) {
                            let _ = tx.send(PtyCmd::Close);
                        }
                    }
                    "kicked" => {
                        let reason = value.get("reason").and_then(|v| v.as_str()).unwrap_or("").to_string();
                        if reason == "account_restricted" || reason == "banned" {
                            break Disconnect::Kicked(reason);
                        }
                        break Disconnect::Kicked(reason);
                    }
                    "error" => {
                        crate::logs::system(&ctx.logs_dir, 100, json!({"event": "server_error_frame", "value": value}));
                    }
                    _ => {}
                }
            }
            Message::Close(_) => break Disconnect::Normal,
            _ => {}
        }
    };
    telemetry.abort();
    writer.abort();
    // Close all pty sessions
    {
        let map = sessions.lock().unwrap();
        for (_, tx) in map.iter() {
            let _ = tx.send(PtyCmd::Close);
        }
    }
    outcome
}

async fn exec_command(
    command: String,
    cwd: Option<String>,
    timeout_sec: u64,
    env_map: HashMap<String, String>,
) -> (i64, String, String) {
    let mut cmd = if cfg!(windows) {
        let mut c = tokio::process::Command::new("cmd");
        c.arg("/C").arg(&command);
        c
    } else {
        let mut c = tokio::process::Command::new("sh");
        c.arg("-c").arg(&command);
        c
    };
    if let Some(dir) = &cwd {
        if !dir.trim().is_empty() {
            cmd.current_dir(dir);
        }
    }
    cmd.envs(&env_map);
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (-1, String::new(), format!("启动命令失败: {}", e)),
    };
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(pipe) = stdout_pipe {
            let mut take = pipe.take(MAX_OUTPUT_BYTES as u64);
            let _ = take.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let err_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(pipe) = stderr_pipe {
            let mut take = pipe.take(MAX_OUTPUT_BYTES as u64);
            let _ = take.read_to_end(&mut buf).await;
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let wait = tokio::time::timeout(Duration::from_secs(timeout_sec.max(1)), child.wait()).await;
    match wait {
        Ok(Ok(status)) => {
            let out = out_task.await.unwrap_or_default();
            let err = err_task.await.unwrap_or_default();
            (status.code().unwrap_or(-1) as i64, out, err)
        }
        Ok(Err(e)) => (1, String::new(), format!("等待进程失败: {}", e)),
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            let out = out_task.await.unwrap_or_default();
            let err = err_task.await.unwrap_or_default();
            (124, out, format!("{}\n[AgentLink] 命令执行超时（{} 秒），进程已终止", err, timeout_sec))
        }
    }
}

async fn spawn_pty(
    link: DeviceLink,
    sessions: PtySessions,
    ctx: Arc<Ctx>,
    session_id: String,
    cols: u16,
    rows: u16,
) {
    let result = (|| -> Result<(), String> {
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
            .map_err(|e| e.to_string())?;
        let shell = if cfg!(windows) {
            std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string())
        } else {
            std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string())
        };
        let mut cmd = CommandBuilder::new(shell);
        if cfg!(windows) {
            cmd.arg("/Q");
        } else {
            cmd.arg("-l");
        }
        cmd.env("TERM", "xterm-256color");
        let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let master = pair.master;

        let (data_tx, mut data_rx) = mpsc::unbounded_channel::<String>();
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if data_tx.send(b64e(&buf[..n])).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        let child = Arc::new(tokio::sync::Mutex::new(child));
        let (exit_tx, mut exit_rx) = mpsc::unbounded_channel::<u32>();
        let child_watch = child.clone();
        std::thread::spawn(move || loop {
            {
                let mut c = child_watch.blocking_lock();
                if let Ok(Some(status)) = c.try_wait() {
                    let _ = exit_tx.send(status.exit_code());
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        });
        let writer = Arc::new(std::sync::Mutex::new(writer));
        let master = Arc::new(std::sync::Mutex::new(master));
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<PtyCmd>();
        sessions.lock().unwrap().insert(session_id.clone(), cmd_tx);

        let logs_dir = ctx.logs_dir.clone();
        let link_task = link.clone();
        let session_owned = session_id.clone();
        tokio::spawn(async move {
            crate::logs::system(&logs_dir, 100, json!({"event": "pty_opened", "session_id": session_owned, "cols": cols, "rows": rows}));
            let sid = session_owned.clone();
            loop {
                tokio::select! {
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            Some(PtyCmd::Input(bytes)) => {
                                let w = writer.clone();
                                let _ = tokio::task::spawn_blocking(move || {
                                    if let Ok(mut w) = w.lock() {
                                        let _ = w.write_all(&bytes);
                                        let _ = w.flush();
                                    }
                                }).await;
                            }
                            Some(PtyCmd::Resize(c, r)) => {
                                if let Ok(m) = master.lock() {
                                    let _ = m.resize(PtySize { rows: r, cols: c, pixel_width: 0, pixel_height: 0 });
                                }
                            }
                            Some(PtyCmd::Close) => {
                                let _ = child.lock().await.kill();
                                break;
                            }
                            None => break,
                        }
                    }
                    Some(chunk) = data_rx.recv() => {
                        if !link_task.send_json(&json!({"type": "pty_data", "session_id": sid, "data": chunk})).await {
                            break;
                        }
                    }
                    Some(code) = exit_rx.recv() => {
                        link_task.send_json(&json!({"type": "pty_exit", "session_id": sid, "code": code})).await;
                        break;
                    }
                }
            }
            sessions.lock().unwrap().remove(&session_owned);
        });
        Ok(())
    })();
    if let Err(e) = result {
        let _ = link
            .send_json(&json!({"type": "pty_exit", "session_id": session_id, "code": -1, "error": e}))
            .await;
    }
}

async fn relay_loop(ctx: Arc<Ctx>) {
    let mut was_enabled = false;
    let mut ticker = tokio::time::interval(Duration::from_secs(10));
    let mut last_log = 0i64;
    let mut networks = Networks::new_with_refreshed_list();
    loop {
        ticker.tick().await;
        let cfg = ctx.snapshot().await;
        if !cfg.relay_enabled && !was_enabled {
            continue;
        }
        networks.refresh(true);
        let total_bytes: u64 = networks
            .iter()
            .map(|(_, d)| d.total_received() + d.total_transmitted())
            .sum();
        let measured_mbps = {
            let mut rt = ctx.relay.lock().await;
            let prev = rt.last_net_bytes;
            rt.last_net_bytes = total_bytes;
            if prev == 0 || total_bytes < prev {
                0.0
            } else {
                let delta = total_bytes - prev;
                ((delta as f64 * 8.0) / 10.0 / 1_000_000.0).min(10_000.0)
            }
        };
        let measured = if cfg.relay_limit_mbps > 0.0 {
            measured_mbps.min(cfg.relay_limit_mbps)
        } else {
            measured_mbps
        };
        let client = sysproc::build_http_client(&cfg);
        let base = config::server_http_base(&cfg);
        let body = json!({
            "enabled": cfg.relay_enabled,
            "node_name": if cfg.relay_node_name.trim().is_empty() { Value::Null } else { json!(cfg.relay_node_name.trim()) },
            "bandwidth_limit_mbps": cfg.relay_limit_mbps,
            "measured_mbps": (measured * 100.0).round() / 100.0,
            "stable_online_seconds": chrono::Utc::now().timestamp() - ctx.started_at,
            "listen_port": cfg.relay_port,
        });
        let resp = client
            .post(format!("{}/api/v1/relay/heartbeat", base))
            .header("X-Agent-Key", &cfg.key)
            .json(&body)
            .send()
            .await;
        match resp {
            Ok(r) if r.status().is_success() => {
                let v: Value = r.json().await.unwrap_or(json!({}));
                let relay = v.get("relay").cloned().unwrap_or(Value::Null);
                let mut rt = ctx.relay.lock().await;
                rt.last_heartbeat_ok = true;
                rt.last_heartbeat_at = Some(chrono::Utc::now().to_rfc3339());
                rt.last_error = None;
                rt.measured_mbps = (measured * 100.0).round() / 100.0;
                rt.bandwidth_limit_mbps = cfg.relay_limit_mbps;
                if let Some(rid) = relay.get("id").and_then(|x| x.as_str()) {
                    rt.relay_id = Some(rid.to_string());
                }
                if let Some(name) = relay.get("node_name").and_then(|x| x.as_str()) {
                    rt.node_name = Some(name.to_string());
                }
                rt.region_country = relay.get("region_country").and_then(|x| x.as_str()).unwrap_or("").to_string();
                rt.region_city = relay.get("region_city").and_then(|x| x.as_str()).unwrap_or("").to_string();
                rt.scarcity_factor = relay.get("region_scarcity_factor").and_then(|x| x.as_f64()).unwrap_or(1.0);
                rt.stability_factor = relay.get("stability_factor").and_then(|x| x.as_f64()).unwrap_or(1.0);
                rt.congestion_level = relay.get("congestion_level").and_then(|x| x.as_i64()).unwrap_or(0);
                rt.nearest = v.get("nearest").cloned().unwrap_or(json!([]));
                let now_ts = chrono::Utc::now().timestamp();
                if cfg.relay_enabled && now_ts - last_log >= 60 {
                    last_log = now_ts;
                    crate::logs::relay(&ctx.logs_dir, cfg.log_max_mb, json!({
                        "event": "relay_heartbeat",
                        "node_name": rt.node_name,
                        "region": format!("{}, {}", rt.region_city, rt.region_country),
                        "measured_mbps": rt.measured_mbps,
                        "congestion_level": rt.congestion_level,
                        "scarcity_factor": rt.scarcity_factor,
                        "stability_factor": rt.stability_factor,
                    }));
                }
                if !cfg.relay_enabled {
                    rt.relay_id = None;
                }
                was_enabled = cfg.relay_enabled;
            }
            Ok(r) => {
                let status = r.status();
                let v: Value = r.json().await.unwrap_or(json!({}));
                let msg = v.get("message").and_then(|x| x.as_str()).unwrap_or("中继心跳失败").to_string();
                let mut rt = ctx.relay.lock().await;
                rt.last_heartbeat_ok = false;
                rt.last_error = Some(format!("{} ({})", msg, status.as_u16()));
                was_enabled = cfg.relay_enabled;
                if !cfg.relay_enabled {
                    rt.relay_id = None;
                }
            }
            Err(e) => {
                let mut rt = ctx.relay.lock().await;
                rt.last_heartbeat_ok = false;
                rt.last_error = Some(e.to_string());
                was_enabled = cfg.relay_enabled;
            }
        }
    }
}

pub fn _unused_b64() -> String {
    STANDARD.encode([0u8; 1])
}
