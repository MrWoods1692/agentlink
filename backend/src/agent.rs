use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use crate::auth::{check_user_banned, AuthUser};
use crate::device_ws::{close_pty_session, device_request, open_pty_session, send_pty_frame, verify_ed25519};
use crate::keys::{find_key_by_plain, user_type_row, KeyAuth};
use crate::state::AppState;
use crate::util::{admin_contact_email, audit, b64, b64_decode, client_ip, new_id, now, ApiError, ApiResult};

pub fn agent_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/agent/exec", post(agent_exec))
        .route("/api/v1/agent/status", get(agent_status))
        .route("/api/v1/agent/pty", get(agent_pty_ws))
        .route("/api/v1/agent/terminals", get(agent_terminals))
        .route("/api/v1/caller/devices", get(caller_devices))
}

#[derive(Deserialize)]
pub struct ExecBody {
    #[serde(default)]
    pub key: String,
    pub command: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub timeout_sec: Option<i64>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    /// Same-account target selection for signed callers (no plain target key required).
    #[serde(default, alias = "key_id")]
    pub target_key_id: String,
    /// Same-account target selector: key_id, device_id, hostname or remark.
    #[serde(default)]
    pub target: String,
}

/// Two devices are considered on the same LAN when their private IPv4 addresses share a /24 prefix.
pub fn same_lan(a: &str, b: &str) -> bool {
    let (Ok(ia), Ok(ib)) = (a.parse::<std::net::Ipv4Addr>(), b.parse::<std::net::Ipv4Addr>()) else {
        return false;
    };
    if !(ia.is_private() || ia.is_loopback()) || !(ib.is_private() || ib.is_loopback()) {
        return false;
    }
    let (a_oct, b_oct) = (ia.octets(), ib.octets());
    a_oct[0] == b_oct[0] && a_oct[1] == b_oct[1] && a_oct[2] == b_oct[2]
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok()).map(|s| s.trim()).filter(|s| !s.is_empty())
}

struct CallerInfo {
    key: KeyAuth,
    device_pubkey: Vec<u8>,
    lan_ips: Vec<String>,
}

async fn verify_caller(state: &AppState, headers: &HeaderMap) -> ApiResult<CallerInfo> {
    let caller_key = header_str(headers, "x-caller-key")
        .or_else(|| header_str(headers, "x-caller-key-id"))
        .ok_or_else(|| ApiError::forbidden("CALLER_MISSING", "缺少调用端 Key"))?;
    let auth = find_key_by_plain(&state.pool, caller_key)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::forbidden("ACL_KEY_DENIED", "调用端 Key 无效"))?;
    check_user_banned(&state.pool, &auth.user_id).await?;
    let ts = header_str(headers, "x-timestamp").ok_or_else(|| ApiError::forbidden("ACL_KEY_DENIED", "缺少签名时间戳"))?;
    let nonce = header_str(headers, "x-nonce").ok_or_else(|| ApiError::forbidden("ACL_KEY_DENIED", "缺少签名随机数"))?;
    let sig = header_str(headers, "x-signature").ok_or_else(|| ApiError::forbidden("ACL_KEY_DENIED", "缺少调用端签名"))?;
    let ts_val: i64 = ts.parse().unwrap_or(0);
    if (chrono::Utc::now().timestamp() - ts_val).abs() > 300 {
        return Err(ApiError::forbidden("ACL_SIGNATURE_EXPIRED", "调用端签名时间戳已过期"));
    }
    let device_row = sqlx::query("SELECT d.device_pubkey, d.lan_ips, d.is_online FROM devices d WHERE d.key_id = ?")
        .bind(&auth.key_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::forbidden("ACL_CLIENT_REQUIRED", "调用端 Key 尚未绑定任何客户端设备，禁止调用"))?;
    let pub_b64: String = device_row.get("device_pubkey");
    let pubkey = b64_decode(&pub_b64).unwrap_or_default();
    let sig_bytes = b64_decode(sig).unwrap_or_default();
    let canonical = format!("{}:{}", ts, nonce);
    if !verify_ed25519(&pubkey, canonical.as_bytes(), &sig_bytes) {
        return Err(ApiError::forbidden("ACL_KEY_DENIED", "调用端签名校验失败，拒绝执行"));
    }
    if !state.hub.use_nonce(&format!("caller:{}:{}", auth.key_id, nonce), 300).await {
        return Err(ApiError::forbidden("ACL_NONCE_REPLAY", "调用端签名 nonce 已使用（疑似重放）"));
    }
    let lan_ips: Vec<String> = serde_json::from_str(&device_row.get::<String, _>("lan_ips")).unwrap_or_default();
    let _online: i64 = device_row.get("is_online");
    Ok(CallerInfo { key: auth, device_pubkey: pubkey, lan_ips })
}

fn caller_headers_present(headers: &HeaderMap) -> bool {
    header_str(headers, "x-caller-key").is_some() || header_str(headers, "x-caller-key-id").is_some()
}

async fn load_device_row(state: &AppState, key_id: &str) -> ApiResult<sqlx::sqlite::SqliteRow> {
    let device = sqlx::query(
        "SELECT id, hostname, device_type, os_info, hw_spec_json, metrics_json, metrics_at, is_online, last_seen_at,
                nat_type, lan_ips, public_ip, current_route, custom_public_host, custom_public_port, local_listen_port,
                public_endpoint_verified, machine_fingerprint
         FROM devices WHERE key_id = ?",
    )
    .bind(key_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    device.ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "DEVICE_OFFLINE", "目标设备尚未接入"))
}

async fn resolve_target(state: &AppState, plain_key: &str) -> ApiResult<(KeyAuth, sqlx::sqlite::SqliteRow)> {
    let auth = find_key_by_plain(&state.pool, plain_key)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::unauthorized("INVALID_KEY", "Key 不存在或已失效"))?;
    check_user_banned(&state.pool, &auth.user_id).await?;
    let device = load_device_row(state, &auth.key_id).await?;
    Ok((auth, device))
}

#[derive(Clone)]
struct TargetCandidate {
    key_id: String,
    user_id: String,
    acl_mode: String,
    key_status: String,
    device_id: String,
    hostname: String,
    remark: String,
}

/// Resolve a same-account target device by key_id, device_id, hostname or remark using the signed caller identity.
/// A caller may only select devices that belong to its own account.
async fn select_same_account_target(
    state: &AppState,
    caller: &CallerInfo,
    selector: &str,
) -> ApiResult<(KeyAuth, sqlx::sqlite::SqliteRow)> {
    let sel = selector.trim();
    if sel.is_empty() {
        return Err(ApiError::bad_request("TARGET_REQUIRED", "缺少目标设备"));
    }
    let rows = sqlx::query(
        "SELECT k.id AS key_id, k.user_id, k.acl_mode, k.status AS key_status, k.remark,
                d.id AS device_id, d.hostname
         FROM device_keys k JOIN devices d ON d.key_id = k.id
         WHERE k.user_id = ? ORDER BY k.created_at ASC",
    )
    .bind(&caller.key.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    if rows.is_empty() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "TARGET_NOT_FOUND", "当前账号下还没有已绑定的设备"));
    }
    let items: Vec<TargetCandidate> = rows
        .iter()
        .map(|r| TargetCandidate {
            key_id: r.get("key_id"),
            user_id: r.get("user_id"),
            acl_mode: r.get("acl_mode"),
            key_status: r.get("key_status"),
            device_id: r.get("device_id"),
            hostname: r.get::<Option<String>, _>("hostname").unwrap_or_default(),
            remark: r.get::<Option<String>, _>("remark").unwrap_or_default(),
        })
        .collect();
    let sel_lower = sel.to_lowercase();
    let pick = |pred: &dyn Fn(&TargetCandidate) -> bool| -> Vec<usize> {
        items.iter().enumerate().filter(|(_, c)| pred(c)).map(|(i, _)| i).collect()
    };
    let by_key = pick(&|c| c.key_id == sel);
    let by_device = pick(&|c| c.device_id == sel);
    let by_host = pick(&|c| !c.hostname.is_empty() && c.hostname.to_lowercase() == sel_lower);
    let by_remark = pick(&|c| !c.remark.is_empty() && c.remark.to_lowercase() == sel_lower);
    let chosen = if !by_key.is_empty() {
        by_key
    } else if !by_device.is_empty() {
        by_device
    } else if !by_host.is_empty() {
        by_host
    } else if !by_remark.is_empty() {
        by_remark
    } else {
        pick(&|c| {
            c.key_id.to_lowercase().starts_with(&sel_lower)
                || c.device_id.to_lowercase().starts_with(&sel_lower)
                || (!c.hostname.is_empty() && c.hostname.to_lowercase().starts_with(&sel_lower))
                || (!c.remark.is_empty() && c.remark.to_lowercase().starts_with(&sel_lower))
        })
    };
    let chosen = match chosen.len() {
        1 => items[chosen[0]].clone(),
        0 => {
            let names: Vec<String> = items
                .iter()
                .map(|c| format!("{} ({})", if c.remark.is_empty() { &c.hostname } else { &c.remark }, c.key_id))
                .collect();
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "TARGET_NOT_FOUND",
                format!("同账号下未找到匹配「{}」的设备；可用设备：{}", sel, names.join("、")),
            ));
        }
        _ => {
            let names: Vec<String> = chosen
                .iter()
                .map(|i| {
                    let c = &items[*i];
                    format!("{} ({})", if c.remark.is_empty() { &c.hostname } else { &c.remark }, c.key_id)
                })
                .collect();
            return Err(ApiError::bad_request(
                "TARGET_AMBIGUOUS",
                format!("「{}」匹配到多台设备：{}；请使用完整的 key_id 或 --target 精确指定", sel, names.join("、")),
            ));
        }
    };
    let target = KeyAuth {
        key_id: chosen.key_id,
        user_id: chosen.user_id,
        key_plain: String::new(),
        device_id: Some(chosen.device_id),
        device_pubkey: None,
        box_pubkey: None,
        acl_mode: chosen.acl_mode,
        key_status: chosen.key_status,
    };
    let device = load_device_row(state, &target.key_id).await?;
    Ok((target, device))
}

async fn ensure_acl_allows(state: &AppState, target: &KeyAuth, caller: &CallerInfo) -> ApiResult<()> {
    if target.acl_mode != "allow_list" {
        return Ok(());
    }
    let allowed: Option<(String,)> = sqlx::query_as(
        "SELECT id FROM key_acl_rules WHERE target_key_id = ? AND allowed_caller_key_id = ?",
    )
    .bind(&target.key_id)
    .bind(&caller.key.key_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    if allowed.is_none() {
        audit(
            &state.pool,
            Some(&caller.key.user_id),
            "acl.denied",
            Some("key"),
            Some(&target.key_id),
            "api",
            json!({"caller_key_id": caller.key.key_id}),
        )
        .await;
        return Err(ApiError::forbidden(
            "ACL_KEY_DENIED",
            "当前调用端不在目标设备的允许列表中，请在控制台设备 ACL 白名单中添加本机 Key",
        ));
    }
    Ok(())
}

/// List devices that belong to the signed caller's account and mark which ones permit this caller.
async fn caller_devices(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let caller = verify_caller(&state, &headers).await?;
    let rows = sqlx::query(
        "SELECT k.id AS key_id, k.remark, k.acl_mode, k.key_prefix, k.key_last4, k.created_at,
                d.id AS device_id, d.hostname, d.device_type, d.os_info, d.is_online, d.last_seen_at,
                d.current_route, d.nat_type
         FROM device_keys k JOIN devices d ON d.key_id = k.id
         WHERE k.user_id = ? ORDER BY k.created_at ASC",
    )
    .bind(&caller.key.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let online_ids: HashSet<String> = state.hub.devices.lock().await.keys().cloned().collect();
    let cutoff = (chrono::Utc::now() - chrono::Duration::seconds(45)).to_rfc3339();
    let mut devices = Vec::new();
    let mut self_info = json!({
        "key_id": caller.key.key_id,
        "device_id": Value::Null,
        "hostname": "",
        "remark": "",
    });
    for r in &rows {
        let key_id: String = r.get("key_id");
        let device_id: String = r.get("device_id");
        let hostname: String = r.get::<Option<String>, _>("hostname").unwrap_or_default();
        let remark: String = r.get::<Option<String>, _>("remark").unwrap_or_default();
        let acl_mode: String = r.get("acl_mode");
        let is_self = key_id == caller.key.key_id;
        let whitelisted = if !is_self && acl_mode == "allow_list" {
            let row: Option<(String,)> = sqlx::query_as(
                "SELECT id FROM key_acl_rules WHERE target_key_id = ? AND allowed_caller_key_id = ?",
            )
            .bind(&key_id)
            .bind(&caller.key.key_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
            row.is_some()
        } else {
            false
        };
        let allowed = is_self || acl_mode != "allow_list" || whitelisted;
        let last_seen: Option<String> = r.get("last_seen_at");
        let fresh = last_seen.as_ref().map(|s| s.as_str() >= cutoff.as_str()).unwrap_or(false);
        let online = online_ids.contains(&device_id) && fresh;
        if is_self {
            self_info = json!({
                "key_id": key_id,
                "device_id": device_id,
                "hostname": hostname,
                "remark": remark,
            });
        }
        devices.push(json!({
            "key_id": key_id,
            "device_id": device_id,
            "name": if !remark.is_empty() { remark.clone() } else if !hostname.is_empty() { hostname.clone() } else { "未命名设备".to_string() },
            "remark": remark,
            "hostname": hostname,
            "device_type": r.get::<Option<String>, _>("device_type").unwrap_or_default(),
            "os_info": r.get::<Option<String>, _>("os_info").unwrap_or_default(),
            "online": online,
            "last_seen_at": last_seen,
            "current_route": r.get::<Option<String>, _>("current_route").unwrap_or_default(),
            "nat_type": r.get::<Option<String>, _>("nat_type").unwrap_or_default(),
            "acl_mode": acl_mode,
            "allowed": allowed,
            "is_self": is_self,
            "key_display": format!("{}••••{}", r.get::<String, _>("key_prefix"), r.get::<String, _>("key_last4")),
            "created_at": r.get::<String, _>("created_at"),
        }));
    }
    Ok(Json(json!({
        "caller": self_info,
        "devices": devices,
        "server_time": now(),
    })))
}

pub async fn authorize_acl(
    state: &AppState,
    headers: &HeaderMap,
    target: &KeyAuth,
    caller: Option<CallerInfo>,
) -> ApiResult<Option<CallerInfo>> {
    if target.acl_mode == "allow_list" {
        if header_str(headers, "x-caller-key").is_none() {
            // Could be a caller-key-id header only
            if header_str(headers, "x-caller-key-id").is_none() {
                return Err(ApiError::forbidden(
                    "ACL_CLIENT_REQUIRED",
                    "目标设备已开启白名单限制，禁止未部署客户端的 Agent 直调官方接口",
                )
                .with("admin_email", json!(admin_contact_email(&state.pool).await)));
            }
        }
        let caller = match caller {
            Some(c) => c,
            None => verify_caller(state, headers).await?,
        };
        let allowed: Option<(String,)> = sqlx::query_as(
            "SELECT id FROM key_acl_rules WHERE target_key_id = ? AND allowed_caller_key_id = ?",
        )
        .bind(&target.key_id)
        .bind(&caller.key.key_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
        if allowed.is_none() {
            audit(
                &state.pool,
                Some(&caller.key.user_id),
                "acl.denied",
                Some("key"),
                Some(&target.key_id),
                "api",
                json!({"caller_key_id": caller.key.key_id}),
            )
            .await;
            return Err(ApiError::forbidden("ACL_KEY_DENIED", "调用端 Key 不在目标设备允许的白名单列表中"));
        }
        Ok(Some(caller))
    } else {
        if caller.is_some() {
            return Ok(caller);
        }
        // allow_all 是默认策略：调用端身份头只是可选元数据，不能因为格式错误把默认开放的
        // 目标变成 403。只有 allow_list 分支才强制校验签名与白名单。
        if header_str(headers, "x-caller-key").is_some() || header_str(headers, "x-caller-key-id").is_some() {
            if let Ok(c) = verify_caller(state, headers).await {
                return Ok(Some(c));
            }
        }
        Ok(None)
    }
}

async fn agent_exec(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ExecBody>,
) -> ApiResult<Json<Value>> {
    let ip = client_ip(&headers);
    let plain_key = header_str(&headers, "x-agent-key")
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| if body.key.trim().is_empty() { None } else { Some(body.key.trim().to_string()) });
    let (target, device_row, caller) = if let Some(plain_key) = plain_key {
        let (target, device_row) = resolve_target(&state, &plain_key).await?;
        // Caller headers are optional metadata for an allow_all target. A malformed caller identity
        // must not turn the default open policy into a 403; only allow_list targets enforce it.
        let caller = if caller_headers_present(&headers) {
            match verify_caller(&state, &headers).await {
                Ok(c) => Some(c),
                Err(e) if target.acl_mode == "allow_all" => None,
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        (target, device_row, caller)
    } else {
        let selector = if !body.target_key_id.trim().is_empty() {
            body.target_key_id.trim()
        } else {
            body.target.trim()
        };
        if selector.is_empty() {
            return Err(ApiError::unauthorized("INVALID_KEY", "缺少目标设备 Key"));
        }
        if !caller_headers_present(&headers) {
            return Err(ApiError::forbidden(
                "ACL_CLIENT_REQUIRED",
                "按设备 ID 或名称调用需要已绑定的调用端身份签名，请先在本机运行 agentlink setup 绑定 Key",
            ));
        }
        let caller = verify_caller(&state, &headers).await?;
        let (target, device_row) = select_same_account_target(&state, &caller, selector).await?;
        (target, device_row, Some(caller))
    };
    let caller = authorize_acl(&state, &headers, &target, caller).await?;

    // Rate limit by target owner type
    if let Some(ut) = user_type_row(&state.pool, &target.user_id).await {
        let role: String = ut.get("role");
        let unlimited = ut.get::<i64, _>("is_admin_unlimited") != 0 || role == "superadmin" || role == "admin";
        if !unlimited {
            let rpm = ut.get::<i64, _>("api_rpm").max(0) as u32;
            if !state.hub.check_rate(&format!("agent:{}", target.user_id), rpm).await {
                return Err(ApiError::too_many("RATE_LIMITED", "API 请求速率超过当前用户类型限制"));
            }
        }
    }

    if body.command.trim().is_empty() {
        return Err(ApiError::bad_request("EMPTY_COMMAND", "command 不能为空"));
    }
    if body.command.len() > 32_768 {
        return Err(ApiError::bad_request("COMMAND_TOO_LONG", "command 长度超出限制"));
    }
    let device_id: String = device_row.get("id");
    let conn = state.hub.devices.lock().await.get(&device_id).cloned();
    let Some(conn) = conn else {
        let _ = sqlx::query("UPDATE devices SET is_online = 0 WHERE id = ?").bind(&device_id).execute(&state.pool).await;
        return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "DEVICE_OFFLINE", "目标设备不在线"));
    };

    // Timeout policy
    let mut max_timeout: i64 = 300;
    if let Some(ut) = user_type_row(&state.pool, &target.user_id).await {
        let role: String = ut.get("role");
        let unlimited = ut.get::<i64, _>("is_admin_unlimited") != 0 || role == "superadmin" || role == "admin";
        let configured = ut.get::<i64, _>("max_exec_timeout_sec");
        max_timeout = if unlimited { 3600 } else if configured <= 0 { 300 } else { configured };
    }
    let requested = body.timeout_sec.unwrap_or(60).clamp(1, max_timeout);

    // Route selection: LAN intersect -> public endpoint -> relay
    let target_lan: Vec<String> = serde_json::from_str(&device_row.get::<String, _>("lan_ips")).unwrap_or_default();
    let target_nat: String = device_row.get("nat_type");
    let target_public_ip: String = device_row.get("public_ip");
    let custom_verified: i64 = device_row.get("public_endpoint_verified");
    let route = if let Some(c) = &caller {
        if !c.lan_ips.is_empty() && c.lan_ips.iter().any(|cip| target_lan.iter().any(|tip| same_lan(cip, tip))) {
            "lan"
        } else if custom_verified != 0 && !target_public_ip.is_empty() {
            "public"
        } else if target_nat == "public" {
            "public"
        } else {
            "relay"
        }
    } else if custom_verified != 0 {
        "public"
    } else {
        "relay"
    };
    let _ = sqlx::query("UPDATE devices SET current_route = ? WHERE id = ?")
        .bind(route)
        .bind(&device_id)
        .execute(&state.pool)
        .await;

    let request_id = new_id("req");
    let started = std::time::Instant::now();
    let timeout = Duration::from_secs(requested as u64 + 8);
    let resp = device_request(
        &state,
        &conn,
        json!({
            "type": "exec_req",
            "command": body.command,
            "cwd": body.cwd,
            "timeout_sec": requested,
            "env": body.env,
        }),
        &request_id,
        timeout,
    )
    .await?;
    let duration_ms = started.elapsed().as_millis() as i64;
    let exit_code = resp.get("exit_code").and_then(|v| v.as_i64()).unwrap_or(-1);
    let stdout = resp.get("stdout").and_then(|v| v.as_str()).unwrap_or("");
    let stderr = resp.get("stderr").and_then(|v| v.as_str()).unwrap_or("");
    audit(
        &state.pool,
        caller.as_ref().map(|c| c.key.user_id.as_str()).or(Some(target.user_id.as_str())),
        "agent.exec",
        Some("key"),
        Some(&target.key_id),
        &ip,
        json!({
            "request_id": request_id,
            "caller_key_id": caller.as_ref().map(|c| c.key.key_id.clone()),
            "exit_code": exit_code,
            "route": route,
            "duration_ms": duration_ms,
            "command_bytes": body.command.len(),
        }),
    )
    .await;
    Ok(Json(json!({
        "request_id": request_id,
        "exit_code": exit_code,
        "stdout": stdout,
        "stderr": stderr,
        "duration_ms": duration_ms,
        "route": route,
    })))
}

#[derive(Deserialize)]
pub struct StatusQuery {
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub key_id: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
}

async fn agent_status(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<StatusQuery>,
) -> ApiResult<Json<Value>> {
    let plain_key = header_str(&headers, "x-agent-key")
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| if q.key.trim().is_empty() { None } else { Some(q.key.trim().to_string()) });
    let selector = q
        .key_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| q.target.as_deref().map(str::trim).filter(|s| !s.is_empty()));
    let target = if let Some(plain_key) = plain_key {
        let target = find_key_by_plain(&state.pool, &plain_key)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .ok_or_else(|| ApiError::unauthorized("INVALID_KEY", "Key 不存在或已失效"))?;
        check_user_banned(&state.pool, &target.user_id).await?;
        target
    } else if let Some(selector) = selector {
        let caller = verify_caller(&state, &headers).await?;
        let (target, _) = select_same_account_target(&state, &caller, selector).await?;
        ensure_acl_allows(&state, &target, &caller).await?;
        target
    } else {
        return Err(ApiError::unauthorized("INVALID_KEY", "缺少目标设备 Key"));
    };
    let row = sqlx::query(
        "SELECT d.id, d.hostname, d.device_type, d.os_info, d.hw_spec_json, d.metrics_json, d.metrics_at, d.is_online,
                d.last_seen_at, d.nat_type, d.current_route, d.public_ip, d.custom_public_host, d.public_endpoint_verified
         FROM devices d WHERE d.key_id = ?",
    )
    .bind(&target.key_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let heartbeat_ok = row
        .as_ref()
        .map(|r| {
            r.get::<Option<String>, _>("last_seen_at")
                .map(|s| s.as_str() > (chrono::Utc::now() - chrono::Duration::seconds(45)).to_rfc3339().as_str())
                .unwrap_or(false)
        })
        .unwrap_or(false);
    let in_hub = if let Some(r) = &row {
        let did: String = r.get("id");
        state.hub.devices.lock().await.contains_key(&did)
    } else {
        false
    };
    let online = in_hub && heartbeat_ok;
    let latest_announcement: Option<(String, String, String)> = sqlx::query_as(
        "SELECT id, title, level FROM announcements WHERE status='published' AND level IN ('important','urgent')
           AND (publish_at IS NULL OR publish_at <= ?) AND (expire_at IS NULL OR expire_at > ?)
         ORDER BY CASE level WHEN 'urgent' THEN 0 ELSE 1 END, created_at DESC LIMIT 1",
    )
    .bind(now())
    .bind(now())
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    let device_json = row.map(|r| {
        json!({
            "hostname": r.get::<String, _>("hostname"),
            "device_type": r.get::<String, _>("device_type"),
            "os_info": r.get::<String, _>("os_info"),
            "hw_spec": serde_json::from_str::<Value>(&r.get::<String, _>("hw_spec_json")).unwrap_or(Value::Null),
            "metrics": serde_json::from_str::<Value>(&r.get::<String, _>("metrics_json")).unwrap_or(Value::Null),
            "last_seen_at": r.get::<Option<String>, _>("last_seen_at"),
            "nat_type": r.get::<String, _>("nat_type"),
            "current_route": r.get::<String, _>("current_route"),
            "has_public_endpoint": r.get::<i64, _>("public_endpoint_verified") != 0,
        })
    });
    Ok(Json(json!({
        "status": if !row_exists(&device_json) { "unbound" } else if online { "online" } else { "offline" },
        "online": online,
        "key_id": target.key_id,
        "acl_mode": target.acl_mode,
        "device": device_json,
        "latest_announcement": latest_announcement.map(|(id, title, level)| json!({"id": id, "title": title, "level": level})),
        "server_time": now(),
    })))
}

fn row_exists(v: &Option<Value>) -> bool {
    v.is_some()
}

#[derive(Deserialize)]
pub struct PtyQuery {
    #[serde(default)]
    pub key_id: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub cols: Option<u16>,
    #[serde(default)]
    pub rows: Option<u16>,
    #[serde(default)]
    pub shell: Option<String>,
}

async fn agent_pty_ws(
    State(state): State<AppState>,
    Query(q): Query<PtyQuery>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let ip = client_ip(&headers);
    let cols = q.cols.unwrap_or(100).clamp(20, 300);
    let rows = q.rows.unwrap_or(30).clamp(5, 120);

    let (target, user_id, route_hint) = if let Some((token, _)) = crate::auth::extract_token(&headers) {
        // Web console session auth
        let user = session_user_from_token(&state, &token).await?;
        let key_id = if let Some(kid) = &q.key_id {
            kid.clone()
        } else if let Some(plain) = &q.key {
            let k = find_key_by_plain(&state.pool, plain)
                .await
                .map_err(|e| ApiError::internal(e.to_string()))?
                .ok_or_else(|| ApiError::unauthorized("INVALID_KEY", "Key 不存在"))?;
            if k.user_id != user.user_id {
                return Err(ApiError::forbidden("FORBIDDEN", "无权访问他人设备"));
            }
            k.key_id
        } else {
            return Err(ApiError::bad_request("MISSING_KEY", "缺少 key_id 参数"));
        };
        let row = sqlx::query("SELECT id, user_id, acl_mode FROM device_keys WHERE id = ? AND user_id = ?")
            .bind(&key_id)
            .bind(&user.user_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
        let row = match row {
            Some(r) => r,
            None => return Err(ApiError::not_found("Key 不存在或无权访问")),
        };
        let target = KeyAuth {
            key_id: row.get("id"),
            user_id: row.get("user_id"),
            key_plain: String::new(),
            device_id: None,
            device_pubkey: None,
            box_pubkey: None,
            acl_mode: row.get("acl_mode"),
            key_status: "bound".into(),
        };
        (target, user.user_id, "relay")
    } else if let Some(plain) = header_str(&headers, "x-agent-key") {
        let target = find_key_by_plain(&state.pool, plain)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .ok_or_else(|| ApiError::unauthorized("INVALID_KEY", "Key 不存在或已失效"))?;
        check_user_banned(&state.pool, &target.user_id).await?;
        if target.acl_mode == "allow_list" {
            let caller_present = header_str(&headers, "x-caller-key").is_some() || header_str(&headers, "x-caller-key-id").is_some();
            if !caller_present {
                return Err(ApiError::forbidden(
                    "ACL_CLIENT_REQUIRED",
                    "目标设备已开启白名单限制，禁止未部署客户端的 Agent 直调官方接口",
                ));
            }
            let caller = verify_caller(&state, &headers).await?;
            let allowed: Option<(String,)> = sqlx::query_as(
                "SELECT id FROM key_acl_rules WHERE target_key_id = ? AND allowed_caller_key_id = ?",
            )
            .bind(&target.key_id)
            .bind(&caller.key.key_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
            if allowed.is_none() {
                return Err(ApiError::forbidden("ACL_KEY_DENIED", "调用端 Key 不在目标设备允许的白名单列表中"));
            }
        }
        let uid = target.user_id.clone();
        (target, uid, "relay")
    } else {
        return Err(ApiError::unauthorized("UNAUTHORIZED", "请先登录控制台或提供 X-Agent-Key"));
    };

    check_user_banned(&state.pool, &target.user_id).await?;
    let device_row = sqlx::query("SELECT id FROM devices WHERE key_id = ?")
        .bind(&target.key_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "DEVICE_OFFLINE", "目标设备尚未接入"))?;
    let device_id: String = device_row.get("id");
    let route = {
        let devices = state.hub.devices.lock().await;
        let Some(conn) = devices.get(&device_id) else {
            return Err(ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "DEVICE_OFFLINE", "目标设备不在线，无法打开 Web Terminal"));
        };
        let r = sqlx::query_scalar::<_, String>("SELECT current_route FROM devices WHERE id = ?")
            .bind(&device_id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        let _ = conn;
        if ["lan", "p2p", "public", "relay"].contains(&r.as_str()) { r } else { "relay".to_string() }
    };
    let (session_id, mut rx) = open_pty_session(&state, &device_id, &target.key_id, &user_id, cols, rows, q.shell.clone()).await?;
    audit(&state.pool, Some(&user_id), "agent.pty_open", Some("key"), Some(&target.key_id), &ip, json!({"session_id": session_id, "route": route})).await;

    let state_clone = state.clone();
    Ok(ws
        .on_upgrade(move |socket| async move {
            let (mut sink, mut stream) = socket.split();
            let ready = json!({
                "type": "ready",
                "session_id": session_id,
                "route": route,
                "cols": cols,
                "rows": rows,
                "notice": format!("已建立加密会话 · 链路 {}", route),
            });
            if sink.send(Message::Text(ready.to_string().into())).await.is_err() {
                close_pty_session(&state_clone, &session_id).await;
                return;
            }
            // Output pump: device -> browser
            let sid_out = session_id.clone();
            let out_task = tokio::spawn(async move {
                while let Some(text) = rx.recv().await {
                    if sink.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                let _ = sid_out;
            });
            // Input pump: browser -> device
            while let Some(Ok(msg)) = stream.next().await {
                match msg {
                    Message::Text(text) => {
                        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue; };
                        match v.get("type").and_then(|x| x.as_str()).unwrap_or("") {
                            "input" => {
                                let data = v.get("data").and_then(|x| x.as_str()).unwrap_or("");
                                send_pty_frame(&state_clone, &session_id, json!({
                                    "type": "pty_input",
                                    "session_id": session_id,
                                    "data": data,
                                }))
                                .await;
                            }
                            "resize" => {
                                let cols = v.get("cols").and_then(|x| x.as_u64()).unwrap_or(100).clamp(20, 300);
                                let rows = v.get("rows").and_then(|x| x.as_u64()).unwrap_or(30).clamp(5, 120);
                                send_pty_frame(&state_clone, &session_id, json!({
                                    "type": "pty_resize",
                                    "session_id": session_id,
                                    "cols": cols,
                                    "rows": rows,
                                }))
                                .await;
                            }
                            "ping" => {}
                            _ => {}
                        }
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            out_task.abort();
            close_pty_session(&state_clone, &session_id).await;
            audit(&state_clone.pool, Some(&user_id), "agent.pty_close", Some("key"), Some(&target.key_id), &ip, json!({"session_id": session_id})).await;
        })
        .into_response())
}

async fn agent_terminals(
    State(state): State<AppState>,
    Query(q): Query<PtyQuery>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let key_id: String = if let Some((token, _)) = crate::auth::extract_token(&headers) {
        let user = session_user_from_token(&state, &token).await?;
        let key_id = if let Some(kid) = &q.key_id {
            kid.clone()
        } else if let Some(plain) = &q.key {
            let k = find_key_by_plain(&state.pool, plain)
                .await
                .map_err(|e| ApiError::internal(e.to_string()))?
                .ok_or_else(|| ApiError::unauthorized("INVALID_KEY", "Key 不存在"))?;
            if k.user_id != user.user_id {
                return Err(ApiError::forbidden("FORBIDDEN", "无权访问他人设备"));
            }
            k.key_id
        } else {
            return Err(ApiError::bad_request("MISSING_KEY", "缺少 key_id 参数"));
        };
        let owned: Option<(String,)> = sqlx::query_as("SELECT id FROM device_keys WHERE id = ? AND user_id = ?")
            .bind(&key_id)
            .bind(&user.user_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
        if owned.is_none() {
            return Err(ApiError::not_found("Key 不存在或无权访问"));
        }
        key_id
    } else if caller_headers_present(&headers) && header_str(&headers, "x-agent-key").is_none() {
        let selector = q
            .key_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| q.target.as_deref().map(str::trim).filter(|s| !s.is_empty()));
        let Some(selector) = selector else {
            return Err(ApiError::bad_request("MISSING_KEY", "缺少 key_id 或 target 参数"));
        };
        let caller = verify_caller(&state, &headers).await?;
        let (target, _) = select_same_account_target(&state, &caller, selector).await?;
        ensure_acl_allows(&state, &target, &caller).await?;
        target.key_id
    } else if let Some(plain) = header_str(&headers, "x-agent-key")
        .map(|s| s.to_string())
        .or_else(|| q.key.clone().filter(|s| !s.trim().is_empty()))
    {
        let target = find_key_by_plain(&state.pool, &plain)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .ok_or_else(|| ApiError::unauthorized("INVALID_KEY", "Key 不存在或已失效"))?;
        check_user_banned(&state.pool, &target.user_id).await?;
        if target.acl_mode == "allow_list" {
            let caller_present =
                header_str(&headers, "x-caller-key").is_some() || header_str(&headers, "x-caller-key-id").is_some();
            if !caller_present {
                return Err(ApiError::forbidden(
                    "ACL_CLIENT_REQUIRED",
                    "目标设备已开启白名单限制，禁止未部署客户端的 Agent 直调官方接口",
                ));
            }
            let caller = verify_caller(&state, &headers).await?;
            let allowed: Option<(String,)> = sqlx::query_as(
                "SELECT id FROM key_acl_rules WHERE target_key_id = ? AND allowed_caller_key_id = ?",
            )
            .bind(&target.key_id)
            .bind(&caller.key.key_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
            if allowed.is_none() {
                return Err(ApiError::forbidden("ACL_KEY_DENIED", "调用端 Key 不在目标设备允许的白名单列表中"));
            }
        }
        target.key_id
    } else {
        return Err(ApiError::unauthorized("UNAUTHORIZED", "请先登录控制台或提供 X-Agent-Key"));
    };

    let device_row = sqlx::query("SELECT id FROM devices WHERE key_id = ?")
        .bind(&key_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "DEVICE_OFFLINE", "目标设备尚未接入"))?;
    let device_id: String = device_row.get("id");
    let conn = {
        let devices = state.hub.devices.lock().await;
        devices.get(&device_id).cloned()
    };
    let Some(conn) = conn else {
        return Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "DEVICE_OFFLINE",
            "目标设备离线，无法检测可用终端",
        ));
    };
    let res = device_request(
        &state,
        &conn,
        json!({"type": "shells_req"}),
        &new_id("term"),
        Duration::from_secs(8),
    )
    .await?;
    Ok(Json(json!({
        "device_id": device_id,
        "shells": res.get("shells").cloned().unwrap_or_else(|| json!([])),
        "default": res.get("default").cloned().unwrap_or_else(|| json!("")),
        "platform": res.get("platform").cloned().unwrap_or_else(|| json!("")),
    })))
}

async fn session_user_from_token(state: &AppState, token: &str) -> ApiResult<AuthUser> {
    let hash = crate::util::sha256_hex(token);
    let row = sqlx::query(
        "SELECT s.id AS session_id, s.user_id, s.csrf_token, s.expires_at, s.revoked, u.role, u.primary_email, u.nickname, u.avatar_url, u.user_type_id
         FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.token_hash = ?",
    )
    .bind(&hash)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .ok_or_else(|| ApiError::unauthorized("UNAUTHORIZED", "登录状态已失效，请重新登录"))?;
    let expires_at: String = row.get("expires_at");
    if expires_at < now() {
        return Err(ApiError::unauthorized("UNAUTHORIZED", "登录状态已过期，请重新登录"));
    }
    let user_id: String = row.get("user_id");
    check_user_banned(&state.pool, &user_id).await?;
    let revoked: i64 = row.get("revoked");
    if revoked != 0 {
        return Err(ApiError::unauthorized("UNAUTHORIZED", "登录状态已失效，请重新登录"));
    }
    Ok(AuthUser {
        user_id,
        role: row.get("role"),
        email: row.get("primary_email"),
        nickname: row.get("nickname"),
        avatar_url: row.get("avatar_url"),
        csrf_token: row.get("csrf_token"),
        session_id: row.get("session_id"),
        user_type_id: row.get("user_type_id"),
        via_bearer: true,
    })
}

// placeholder to silence unused import warning if b64 helpers change
#[allow(dead_code)]
fn _unused() -> String {
    b64(&[])
}
