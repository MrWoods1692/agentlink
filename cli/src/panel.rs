use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use sysinfo::{Disks, System};

use crate::ctx::Ctx;
use crate::proc as sysproc;

const PANEL_HTML: &str = include_str!("panel.html");

fn token_ok(ctx_cfg: &crate::config::Config, headers: &HeaderMap, query_token: Option<&String>) -> bool {
    if let Some(t) = query_token {
        if t == &ctx_cfg.local_panel_token && !t.is_empty() {
            return true;
        }
    }
    if let Some(v) = headers.get("x-panel-token").and_then(|v| v.to_str().ok()) {
        if v == ctx_cfg.local_panel_token {
            return true;
        }
    }
    if let Some(cookie) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
        for part in cookie.split(';') {
            if let Some(val) = part.trim().strip_prefix("al_panel=") {
                if val == ctx_cfg.local_panel_token {
                    return true;
                }
            }
        }
    }
    false
}

fn unauthorized() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({"error": "PANEL_UNAUTHORIZED", "message": "本地管理面板需要访问令牌，请在终端运行 agentlink panel --open"})),
    )
        .into_response()
}

pub async fn serve_panel(ctx: Arc<Ctx>, port: u16) -> Result<(), String> {
    let app = Router::new()
        .route("/", get(panel_index))
        .route("/api/panel/status", get(api_status))
        .route("/api/panel/overview", get(api_overview))
        .route("/api/panel/network", get(api_network_get).put(api_network_put))
        .route("/api/panel/net/test", post(api_net_test))
        .route("/api/panel/relay", get(api_relay_get).put(api_relay_put))
        .route("/api/panel/logs", get(api_logs))
        .route("/api/panel/diagnostics", get(api_diagnostics))
        .route("/api/panel/autostart", put(api_autostart))
        .route("/api/panel/update", get(api_update_get).post(api_update_post).put(api_update_put))
        .route("/api/panel/public-endpoint/verify", post(api_public_endpoint_verify))
        .route("/api/panel/rebind", post(api_rebind))
        .route("/api/panel/action/{action}", post(api_action))
        .with_state(ctx);
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("本地面板端口 {} 绑定失败: {}", port, e))?;
    axum::serve(listener, app).await.map_err(|e| e.to_string())
}

async fn panel_index(
    State(ctx): State<Arc<Ctx>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let cfg = ctx.snapshot().await;
    let qtok = q.get("token");
    if !token_ok(&cfg, &headers, qtok) {
        return (
            StatusCode::UNAUTHORIZED,
        Html("<html><body style='background:#F5F5F7;color:#1D1D1F;font-family:system-ui,sans-serif;padding:48px'><h2>AgentLink 本地管理面板</h2><p>需要访问令牌。请在终端运行 <code>agentlink panel --open</code> 打开。</p></body></html>"),
        )
            .into_response();
    }
    let mut resp = Html(PANEL_HTML).into_response();
    if let Some(t) = qtok {
        if t == &cfg.local_panel_token {
            let cookie = format!("al_panel={}; Path=/; HttpOnly; SameSite=Strict; Max-Age=86400", cfg.local_panel_token);
            if let Ok(v) = HeaderValue::from_str(&cookie) {
                resp.headers_mut().append(header::SET_COOKIE, v);
            }
        }
    }
    resp
}

async fn api_status(State(ctx): State<Arc<Ctx>>, headers: HeaderMap) -> Response {
    let cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) {
        return unauthorized();
    }
    let mut sys = System::new_all();
    sys.refresh_all();
    let mut disks = Disks::new_with_refreshed_list();
    let metrics = sysproc::collect_metrics(&mut sys, &mut disks);
    let spec = sysproc::hw_spec(&sys);
    let relay = ctx.relay.lock().await;
    let uptime = chrono::Utc::now().timestamp() - ctx.started_at;
    Json(json!({
        "app_version": env!("CARGO_PKG_VERSION"),
        "online": true,
        "server_url": cfg.server_url,
        "key_display": crate::config::mask_key(&cfg.key),
        "key": {
            "prefix": cfg.key.chars().take(12).collect::<String>(),
            "last4": cfg.key.chars().rev().take(4).collect::<String>().chars().rev().collect::<String>(),
            "device_id": cfg.device_id,
            "acl_mode": "unknown",
        },
        "hostname": sysproc::hostname(),
        "os_info": sysproc::os_info(),
        "platform": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        "nat_type": sysproc::detect_nat_type(),
        "lan_ip": sysproc::local_ip(),
        "hw_spec": spec,
        "metrics": metrics,
        "route": "unknown",
        "started_at": ctx.started_at,
        "uptime_sec": uptime,
        "logs_dir": ctx.logs_dir.to_string_lossy(),
        "relay": {
            "enabled": cfg.relay_enabled,
            "limit_mbps": cfg.relay_limit_mbps,
            "node_name": cfg.relay_node_name,
            "relay_port": cfg.relay_port,
            "relay_id": relay.relay_id,
            "region_country": relay.region_country,
            "region_city": relay.region_city,
            "scarcity_factor": relay.scarcity_factor,
            "stability_factor": relay.stability_factor,
            "congestion_level": relay.congestion_level,
            "measured_mbps": relay.measured_mbps,
            "last_heartbeat_ok": relay.last_heartbeat_ok,
            "last_heartbeat_at": relay.last_heartbeat_at,
            "last_error": relay.last_error,
            "nearest": relay.nearest,
            "today_contribution": relay.total_contribution_today,
            "monthly_bytes": relay.monthly_bytes,
        },
        "panel_port": cfg.panel_port,
        "autostart": cfg.autostart,
        "auto_update": cfg.auto_update,
    }))
    .into_response()
}

async fn api_overview(State(ctx): State<Arc<Ctx>>, headers: HeaderMap) -> Response {
    let cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) {
        return unauthorized();
    }
    let client = sysproc::build_http_client(&cfg);
    let url = format!("{}/api/v1/device/overview", crate::config::server_http_base(&cfg));
    match client.get(&url).header("X-Agent-Key", &cfg.key).send().await {
        Ok(resp) => match resp.json::<Value>().await {
            Ok(v) => Json(v).into_response(),
            Err(e) => Json(json!({"error": "PARSE_ERROR", "message": e.to_string()})).into_response(),
        },
        Err(e) => Json(json!({"error": "SERVER_UNREACHABLE", "message": e.to_string()})).into_response(),
    }
}

async fn api_network_get(State(ctx): State<Arc<Ctx>>, headers: HeaderMap) -> Response {
    let cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) {
        return unauthorized();
    }
    Json(json!({
        "net_mode": cfg.net_mode,
        "proxy_url": crate::logs::redact_url(&cfg.proxy_url),
        "bind_interface": cfg.bind_interface,
        "bypass_private": true,
        "custom_public_host": cfg.custom_public_host,
        "custom_public_port": cfg.custom_public_port,
        "custom_local_port": cfg.custom_local_port,
        "custom_proto": cfg.custom_proto,
        "public_endpoint_verified": cfg.public_endpoint_verified,
        "nat_type": sysproc::detect_nat_type(),
        "lan_ip": sysproc::local_ip(),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct NetworkPut {
    pub net_mode: String,
    #[serde(default)]
    pub custom_public_host: String,
    #[serde(default)]
    pub custom_public_port: u16,
    #[serde(default)]
    pub custom_local_port: u16,
}

async fn api_network_put(
    State(ctx): State<Arc<Ctx>>,
    headers: HeaderMap,
    Json(body): Json<NetworkPut>,
) -> Response {
    let cfg_now = ctx.snapshot().await;
    if !token_ok(&cfg_now, &headers, None) {
        return unauthorized();
    }
    if body.net_mode != "direct" {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "INVALID_NET_MODE", "message": "当前版本固定使用本机直连，不再支持代理配置"}))).into_response();
    }
    let mode_label = body.net_mode.clone();
    let mut cfg = cfg_now.clone();
    cfg.net_mode = "direct".to_string();
    cfg.proxy_url.clear();
    cfg.bind_interface.clear();
    cfg.custom_public_host = body.custom_public_host.trim().to_string();
    cfg.custom_public_port = body.custom_public_port;
    cfg.custom_local_port = body.custom_local_port;
    cfg.custom_proto = "tcp".to_string();
    // Only the server verification endpoint may set this flag.
    if cfg.custom_public_host != cfg_now.custom_public_host || cfg.custom_public_port != cfg_now.custom_public_port
        || cfg.custom_local_port != cfg_now.custom_local_port || cfg.custom_proto != cfg_now.custom_proto {
        cfg.public_endpoint_verified = false;
    }
    if let Err(e) = crate::config::save_config(&cfg) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "SAVE_FAILED", "message": e}))).into_response();
    }
    *ctx.cfg.write().await = cfg;
    crate::logs::system(&ctx.logs_dir, 100, json!({"event": "network_updated", "net_mode": mode_label}));
    Json(json!({"ok": true, "message": "网络设置已保存并热生效"})).into_response()
}

async fn api_public_endpoint_verify(State(ctx): State<Arc<Ctx>>, headers: HeaderMap) -> Response {
    let mut cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) { return unauthorized(); }
    match crate::network::verify_endpoint(&mut cfg).await {
        Ok(message) => { *ctx.cfg.write().await = cfg; Json(json!({"ok": true, "message": message})).into_response() }
        Err(message) => { *ctx.cfg.write().await = cfg; (StatusCode::BAD_REQUEST, Json(json!({"error": "PUBLIC_ENDPOINT_UNVERIFIED", "message": message}))).into_response() }
    }
}

async fn api_net_test(State(ctx): State<Arc<Ctx>>, headers: HeaderMap) -> Response {
    let cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) {
        return unauthorized();
    }
    let client = sysproc::build_http_client(&cfg);
    let started = std::time::Instant::now();
    let health_url = format!("{}/healthz", crate::config::server_http_base(&cfg));
    let (server_ok, server_err, status) = match client.get(&health_url).send().await {
        Ok(resp) => (resp.status().is_success(), None, resp.status().as_u16()),
        Err(e) => (false, Some(e.to_string()), 0),
    };
    let latency_ms = started.elapsed().as_millis() as u64;
    let mut endpoint_ok = Value::Null;
    let mut endpoint_error: Option<String> = None;
    if !cfg.custom_public_host.is_empty() && cfg.custom_public_port > 0 {
        let addr = format!("{}:{}", cfg.custom_public_host, cfg.custom_public_port);
        match tokio::time::timeout(Duration::from_secs(3), tokio::net::TcpStream::connect(&addr)).await {
            Ok(Ok(_)) => endpoint_ok = json!(true),
            Ok(Err(e)) => {
                endpoint_ok = json!(false);
                endpoint_error = Some(e.to_string());
            }
            Err(_) => {
                endpoint_ok = json!(false);
                endpoint_error = Some("连接超时".to_string());
            }
        }
    }
    Json(json!({
        "server_reachable": server_ok,
        "http_status": status,
        "server_latency_ms": latency_ms,
        "error": server_err,
        "public_endpoint_ok": endpoint_ok,
        "public_endpoint_error": endpoint_error,
        "net_mode": cfg.net_mode,
        "nat_type": sysproc::detect_nat_type(),
        "lan_ip": sysproc::local_ip(),
    }))
    .into_response()
}

async fn api_relay_get(State(ctx): State<Arc<Ctx>>, headers: HeaderMap) -> Response {
    let cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) {
        return unauthorized();
    }
    let relay = ctx.relay.lock().await;
    Json(json!({
        "enabled": cfg.relay_enabled,
        "limit_mbps": cfg.relay_limit_mbps,
        "node_name": cfg.relay_node_name,
        "relay_port": cfg.relay_port,
        "runtime": {
            "relay_id": relay.relay_id,
            "region_country": relay.region_country,
            "region_city": relay.region_city,
            "scarcity_factor": relay.scarcity_factor,
            "stability_factor": relay.stability_factor,
            "congestion_level": relay.congestion_level,
            "measured_mbps": relay.measured_mbps,
            "last_heartbeat_ok": relay.last_heartbeat_ok,
            "last_heartbeat_at": relay.last_heartbeat_at,
            "last_error": relay.last_error,
            "nearest": relay.nearest,
            "today_contribution": relay.total_contribution_today,
            "monthly_bytes": relay.monthly_bytes,
        }
    }))
    .into_response()
}

#[derive(Deserialize)]
pub struct RelayPut {
    pub enabled: bool,
    #[serde(default)]
    pub limit_mbps: f64,
    #[serde(default)]
    pub node_name: String,
    #[serde(default)]
    pub relay_port: u16,
}

async fn api_relay_put(
    State(ctx): State<Arc<Ctx>>,
    headers: HeaderMap,
    Json(body): Json<RelayPut>,
) -> Response {
    let mut cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) {
        return unauthorized();
    }
    let name = body.node_name.trim().to_string();
    if !name.is_empty() && (name.chars().count() < 2 || name.chars().count() > 32) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "INVALID_NODE_NAME", "message": "节点名称长度需为 2–32 个字符"}))).into_response();
    }
    if !body.limit_mbps.is_finite() || body.limit_mbps < 0.0 {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "INVALID_LIMIT", "message": "带宽上限不能为负数"}))).into_response();
    }
    if body.enabled {
        match crate::network::enable_relay(&mut cfg).await {
            Ok(_) => {}
            Err(message) => { *ctx.cfg.write().await = cfg; return (StatusCode::BAD_REQUEST, Json(json!({"error": "PUBLIC_ENDPOINT_UNVERIFIED", "message": message}))).into_response(); }
        }
    }
    cfg.relay_enabled = body.enabled;
    cfg.relay_limit_mbps = body.limit_mbps;
    cfg.relay_node_name = name;
    if body.relay_port >= 1024 {
        cfg.relay_port = body.relay_port;
    }
    if let Err(e) = crate::config::save_config(&cfg) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "SAVE_FAILED", "message": e}))).into_response();
    }
    *ctx.cfg.write().await = cfg;
    crate::logs::system(&ctx.logs_dir, 100, json!({"event": "relay_config_updated", "enabled": body.enabled, "limit_mbps": body.limit_mbps}));
    Json(json!({"ok": true, "message": if body.enabled { "公网入口验证通过，中继贡献已开启" } else { "中继贡献已关闭" }})).into_response()
}

async fn api_update_get(State(ctx): State<Arc<Ctx>>, headers: HeaderMap) -> Response {
    let cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) { return unauthorized(); }
    match crate::update::check(&cfg).await {
        Ok(release) => {
            let mut v = release.as_json();
            v["auto_update"] = json!(cfg.auto_update);
            Json(v).into_response()
        }
        Err(message) => (StatusCode::BAD_GATEWAY, Json(json!({"error": "UPDATE_CHECK_FAILED", "message": message}))).into_response(),
    }
}

#[derive(Deserialize)]
pub struct UpdateSettingsBody {
    pub auto_update: bool,
}

async fn api_update_put(
    State(ctx): State<Arc<Ctx>>,
    headers: HeaderMap,
    Json(body): Json<UpdateSettingsBody>,
) -> Response {
    let mut cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) { return unauthorized(); }
    cfg.auto_update = body.auto_update;
    if let Err(e) = crate::config::save_config(&cfg) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "SAVE_FAILED", "message": e}))).into_response();
    }
    *ctx.cfg.write().await = cfg;
    crate::logs::system(&ctx.logs_dir, 100, json!({"event": "auto_update_changed", "enabled": body.auto_update}));
    Json(json!({
        "ok": true,
        "auto_update": body.auto_update,
        "message": if body.auto_update { "已开启后台自动更新" } else { "已关闭后台自动更新" }
    }))
    .into_response()
}

async fn api_update_post(State(ctx): State<Arc<Ctx>>, headers: HeaderMap) -> Response {
    let cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) { return unauthorized(); }
    match crate::update::check(&cfg).await {
        Ok(release) if release.available => match crate::update::install(
            &cfg,
            &release,
            crate::update::UpdateOrigin::Daemon { allow_elevation: true },
        )
        .await
        {
            Ok(result) => {
                let message = format!("已安装 v{}，服务即将自动重启", result.version);
                // Give the HTTP response time to flush; the waiter restarts the daemon from the new binary.
                tokio::spawn(async {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    std::process::exit(0);
                });
                Json(json!({"ok": true, "message": message})).into_response()
            }
            Err(message) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "UPDATE_FAILED", "message": message}))).into_response(),
        },
        Ok(_) => Json(json!({"ok": true, "message": "当前已是最新版本"})).into_response(),
        Err(message) => (StatusCode::BAD_GATEWAY, Json(json!({"error": "UPDATE_CHECK_FAILED", "message": message}))).into_response(),
    }
}

async fn api_logs(
    State(ctx): State<Arc<Ctx>>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) {
        return unauthorized();
    }
    let category = q.get("category").cloned().unwrap_or_else(|| "system".into());
    let query = q.get("query").cloned().unwrap_or_default();
    let limit: usize = q.get("limit").and_then(|s| s.parse().ok()).unwrap_or(100).clamp(1, 500);
    let offset: usize = q.get("offset").and_then(|s| s.parse().ok()).unwrap_or(0);
    let (total, logs) = crate::logs::read_logs(&ctx.logs_dir, &category, &query, limit, offset);
    Json(json!({"category": category, "total": total, "logs": logs, "limit": limit, "offset": offset})).into_response()
}

async fn api_diagnostics(State(ctx): State<Arc<Ctx>>, headers: HeaderMap) -> Response {
    let cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) {
        return unauthorized();
    }
    let diag = crate::logs::diagnostics(&cfg, &ctx.logs_dir);
    let mut resp = Json(diag).into_response();
    resp.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"agentlink-diagnostics.json\""),
    );
    resp
}

#[derive(Deserialize)]
pub struct AutostartBody {
    pub enabled: bool,
}

async fn api_autostart(
    State(ctx): State<Arc<Ctx>>,
    headers: HeaderMap,
    Json(body): Json<AutostartBody>,
) -> Response {
    let mut cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) {
        return unauthorized();
    }
    match crate::autostart::apply(body.enabled) {
        Ok(msg) => {
            cfg.autostart = body.enabled;
            let _ = crate::config::save_config(&cfg);
            *ctx.cfg.write().await = cfg;
            crate::logs::system(&ctx.logs_dir, 100, json!({"event": "autostart_changed", "enabled": body.enabled}));
            Json(json!({"ok": true, "enabled": body.enabled, "message": msg})).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "AUTOSTART_FAILED", "message": e}))).into_response(),
    }
}

#[derive(Deserialize)]
pub struct RebindBody {
    pub key: String,
}

async fn api_rebind(
    State(ctx): State<Arc<Ctx>>,
    headers: HeaderMap,
    Json(body): Json<RebindBody>,
) -> Response {
    let mut cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) {
        return unauthorized();
    }
    let key = body.key.trim().to_string();
    if !key.starts_with("al_live_") {
        return (StatusCode::BAD_REQUEST, Json(json!({"error": "INVALID_KEY", "message": "Key 格式无效（应以 al_live_ 开头）"}))).into_response();
    }
    let identity = match crate::crypto::Identity::from_config(&cfg.ed25519_secret, &cfg.x25519_secret) {
        Ok(i) => i,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({"error": "IDENTITY_ERROR", "message": e}))).into_response(),
    };
    cfg.key = key;
    let client = sysproc::build_http_client(&cfg);
    let payload = sysproc::device_payload(&cfg, &identity);
    let url = format!("{}/api/v1/devices/bind", crate::config::server_http_base(&cfg));
    match client.post(&url).json(&payload).send().await {
        Ok(resp) => {
            let status = resp.status();
            let body: Value = resp.json().await.unwrap_or(json!({}));
            if status.is_success() {
                cfg.device_id = body.get("device_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let _ = crate::config::save_config(&cfg);
                *ctx.cfg.write().await = cfg;
                crate::logs::system(&ctx.logs_dir, 100, json!({"event": "key_rebound", "device_id": body.get("device_id")}));
                Json(json!({"ok": true, "message": "Key 已更换并重新绑定，服务即将重启", "device_id": body.get("device_id")})).into_response()
            } else {
                let err = body.get("error").and_then(|v| v.as_str()).unwrap_or("BIND_FAILED");
                let msg = body.get("message").and_then(|v| v.as_str()).unwrap_or("绑定失败");
                let admin_email = body.get("admin_email").and_then(|v| v.as_str());
                (status, Json(json!({"error": err, "message": msg, "admin_email": admin_email}))).into_response()
            }
        }
        Err(e) => (StatusCode::BAD_GATEWAY, Json(json!({"error": "SERVER_UNREACHABLE", "message": e.to_string()}))).into_response(),
    }
}

async fn api_action(
    State(ctx): State<Arc<Ctx>>,
    headers: HeaderMap,
    Path(action): Path<String>,
) -> Response {
    let cfg = ctx.snapshot().await;
    if !token_ok(&cfg, &headers, None) {
        return unauthorized();
    }
    match action.as_str() {
        "restart" => {
            crate::logs::system(&ctx.logs_dir, 100, json!({"event": "panel_restart_requested"}));
            spawn_detached_self(&format!("restart-waiter {}", std::process::id()));
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_millis(400)).await;
                std::process::exit(0);
            });
            Json(json!({"ok": true, "message": "守护进程正在重启"})).into_response()
        }
        "stop" => {
            crate::logs::system(&ctx.logs_dir, 100, json!({"event": "panel_stop_requested"}));
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                std::process::exit(0);
            });
            Json(json!({"ok": true, "message": "守护进程已停止"})).into_response()
        }
        _ => (StatusCode::BAD_REQUEST, Json(json!({"error": "UNKNOWN_ACTION", "message": "未知操作"}))).into_response(),
    }
}

pub fn spawn_detached_self(arg: &str) {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(_) => return,
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.args(arg.split_whitespace());
    cmd.stdin(std::process::Stdio::null());
    cmd.stdout(std::process::Stdio::null());
    cmd.stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x00000008 | 0x00000200);
    }
    let _ = cmd.spawn();
}
