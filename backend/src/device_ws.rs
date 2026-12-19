use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

use crate::state::{derive_ws_key, gen_server_ephemeral, AppState, DeviceConn, PtyBridge, SessionCrypto};
use crate::util::{b64, b64_decode, client_ip, new_id, now};

pub fn verify_ed25519(pubkey: &[u8], message: &[u8], signature: &[u8]) -> bool {
    let Ok(pk_arr) = <[u8; 32]>::try_from(pubkey) else {
        return false;
    };
    let Ok(vk) = VerifyingKey::from_bytes(&pk_arr) else {
        return false;
    };
    let Ok(sig_arr) = <[u8; 64]>::try_from(signature) else {
        return false;
    };
    let sig = Signature::from_bytes(&sig_arr);
    vk.verify(message, &sig).is_ok()
}

#[derive(Deserialize)]
pub struct WsAuthQuery {
    pub key: Option<String>,
    pub ts: Option<String>,
    pub nonce: Option<String>,
    pub sig: Option<String>,
}

pub async fn device_ws(
    State(state): State<AppState>,
    Query(q): Query<WsAuthQuery>,
    headers: axum::http::HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, crate::util::ApiError> {
    let ip = client_ip(&headers);
    let key = q
        .key
        .clone()
        .or_else(|| headers.get("x-agent-key").and_then(|v| v.to_str().ok()).map(|s| s.to_string()))
        .ok_or_else(|| crate::util::ApiError::unauthorized("INVALID_KEY", "缺少 Key"))?;
    let ts = q.ts.clone().unwrap_or_default();
    let nonce = q.nonce.clone().unwrap_or_default();
    let sig = q.sig.clone().unwrap_or_default();
    let auth = crate::keys::find_key_by_plain(&state.pool, &key)
        .await
        .map_err(|e| crate::util::ApiError::internal(e.to_string()))?
        .ok_or_else(|| crate::util::ApiError::unauthorized("INVALID_KEY", "Key 不存在或已失效"))?;
    crate::auth::check_user_banned(&state.pool, &auth.user_id).await?;
    let device_row = sqlx::query("SELECT id, device_pubkey, box_pubkey, lan_ips, public_ip, machine_fingerprint FROM devices WHERE key_id = ?")
        .bind(&auth.key_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| crate::util::ApiError::internal(e.to_string()))?
        .ok_or_else(|| crate::util::ApiError::bad_request("DEVICE_NOT_BOUND", "该 Key 尚未绑定设备，请先执行 agentlink setup"))?;
    let device_id: String = device_row.get("id");
    let pubkey_b64: String = device_row.get("device_pubkey");
    let pubkey = b64_decode(&pubkey_b64).ok_or_else(|| crate::util::ApiError::internal("设备公钥损坏"))?;
    let box_b64: String = device_row.get::<Option<String>, _>("box_pubkey").unwrap_or_default();
    let box_bytes = b64_decode(&box_b64).filter(|v| v.len() == 32).ok_or_else(|| {
        crate::util::ApiError::bad_request("DEVICE_CRYPTO_MISSING", "设备缺少 X25519 加密公钥，请重新执行 agentlink setup")
    })?;
    let mut box_pub = [0u8; 32];
    box_pub.copy_from_slice(&box_bytes);
    if ts.is_empty() || nonce.is_empty() || sig.is_empty() {
        return Err(crate::util::ApiError::unauthorized("SIGNATURE_REQUIRED", "缺少设备签名参数"));
    }
    let ts_val: i64 = ts.parse().unwrap_or(0);
    if (chrono::Utc::now().timestamp() - ts_val).abs() > 300 {
        return Err(crate::util::ApiError::unauthorized("SIGNATURE_EXPIRED", "设备签名时间戳已过期"));
    }
    let sig_bytes = b64_decode(&sig).unwrap_or_default();
    let canonical = format!("ws:{}:{}", ts, nonce);
    if !verify_ed25519(&pubkey, canonical.as_bytes(), &sig_bytes) {
        return Err(crate::util::ApiError::unauthorized("SIGNATURE_INVALID", "设备签名校验失败"));
    }
    if !state.hub.use_nonce(&format!("dev:{}:{}", auth.key_id, nonce), 300).await {
        return Err(crate::util::ApiError::unauthorized("NONCE_REPLAY", "设备签名 nonce 已被使用"));
    }
    let lan_ips: Vec<String> = serde_json::from_str(&device_row.get::<String, _>("lan_ips")).unwrap_or_default();
    let public_ip: String = device_row.get("public_ip");
    let device_id_clone = device_id.clone();
    let state_clone = state.clone();
    Ok(ws.on_upgrade(move |socket| async move {
        handle_device_socket(
            state_clone,
            socket,
            auth,
            device_id_clone,
            box_pub,
            lan_ips,
            public_ip,
            ip,
        )
        .await;
    })
    .into_response())
}

async fn handle_device_socket(
    state: AppState,
    socket: WebSocket,
    auth: crate::keys::KeyAuth,
    device_id: String,
    box_pub: [u8; 32],
    lan_ips: Vec<String>,
    public_ip: String,
    ip: String,
) {
    let (mut sink, mut stream) = socket.split();
    let (secret, server_pub) = gen_server_ephemeral();
    let session_id = new_id("wss");
    let key = derive_ws_key(&secret, &box_pub, &session_id);
    let crypto = Arc::new(SessionCrypto::new(key));
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();

    // Writer task
    let writer = tokio::spawn(async move {
        while let Some(text) = rx.recv().await {
            if sink.send(Message::Text(text.into())).await.is_err() {
                break;
            }
        }
    });

    // Send plaintext hello with server ephemeral public key
    let hello = json!({
        "type": "hello",
        "session_id": session_id,
        "box_pub": b64(&server_pub),
        "heartbeat_interval": 5,
        "server_time": now(),
    });
    if sink_direct_send(&tx, hello.to_string()).is_err() {
        writer.abort();
        return;
    }

    let conn = Arc::new(DeviceConn {
        device_id: device_id.clone(),
        key_id: auth.key_id.clone(),
        user_id: auth.user_id.clone(),
        tx: tx.clone(),
        crypto,
        send_lock: tokio::sync::Mutex::new(()),
        connected_at: chrono::Utc::now().timestamp(),
        lan_ips: lan_ips.clone(),
        public_ip: public_ip.clone(),
    });
    {
        let mut devices = state.hub.devices.lock().await;
        if let Some(old) = devices.insert(device_id.clone(), conn.clone()) {
            let _ = old.send_json(&json!({"type": "kicked", "reason": "new_connection"})).await;
        }
    }
    let ts = now();
    let _ = sqlx::query("UPDATE devices SET is_online = 1, last_seen_at = ?, public_ip = CASE WHEN ? <> '' THEN ? ELSE public_ip END WHERE id = ?")
        .bind(&ts)
        .bind(&public_ip)
        .bind(&public_ip)
        .bind(&device_id)
        .execute(&state.pool)
        .await;
    let _ = crate::util::audit(&state.pool, Some(&auth.user_id), "device.online", Some("device"), Some(&device_id), &ip, json!({"key_id": auth.key_id})).await;

    let mut last_db_touch = chrono::Utc::now().timestamp();
    let mut heartbeat_missed = 0u32;

    loop {
        let msg = tokio::select! {
            m = stream.next() => m,
            _ = tokio::time::sleep(Duration::from_secs(20)) => {
                heartbeat_missed += 1;
                if heartbeat_missed > 6 {
                    break;
                }
                continue;
            }
        };
        let Some(Ok(msg)) = msg else { break; };
        match msg {
            Message::Text(text) => {
                heartbeat_missed = 0;
                let Ok(env) = serde_json::from_str::<Value>(&text) else { continue; };
                if env.get("t").and_then(|v| v.as_str()) != Some("e") {
                    continue;
                }
                let n = env.get("n").and_then(|v| v.as_u64()).unwrap_or(u64::MAX);
                let Some(data) = env.get("d").and_then(|v| v.as_str()).and_then(b64_decode) else { continue; };
                let Some(pt) = conn.crypto.open(n, &data) else {
                    let _ = conn.send_json(&json!({"type": "error", "error": "CRYPTO_REPLAY", "message": "加密帧序号异常"})).await;
                    break;
                };
                let Ok(value) = serde_json::from_slice::<Value>(&pt) else { continue; };
                let mtype = value.get("type").and_then(|v| v.as_str()).unwrap_or("");
                if mtype == "exec_res" || mtype == "logs_res" || mtype == "shells_res" {
                    if let Some(rid) = value.get("request_id").and_then(|v| v.as_str()) {
                        if let Some(txw) = state.hub.pending.lock().await.remove(rid) {
                            let _ = txw.send(value);
                        }
                    }
                    continue;
                }
                if mtype == "telemetry" {
                    let metrics = value.get("metrics").cloned().unwrap_or(Value::Null);
                    let hw = value.get("hw_spec").cloned();
                    let ts = now();
                    if let Some(hw) = hw {
                        let _ = sqlx::query("UPDATE devices SET metrics_json = ?, metrics_at = ?, last_seen_at = ?, hw_spec_json = ?, os_info = COALESCE(?, os_info), hostname = COALESCE(?, hostname), device_type = COALESCE(?, device_type) WHERE id = ?")
                            .bind(metrics.to_string())
                            .bind(&ts)
                            .bind(&ts)
                            .bind(hw.to_string())
                            .bind(value.get("os_info").and_then(|v| v.as_str()))
                            .bind(value.get("hostname").and_then(|v| v.as_str()))
                            .bind(value.get("device_type").and_then(|v| v.as_str()))
                            .bind(&device_id)
                            .execute(&state.pool)
                            .await;
                    } else {
                        let _ = sqlx::query("UPDATE devices SET metrics_json = ?, metrics_at = ?, last_seen_at = ? WHERE id = ?")
                            .bind(metrics.to_string())
                            .bind(&ts)
                            .bind(&ts)
                            .bind(&device_id)
                            .execute(&state.pool)
                            .await;
                    }
                    last_db_touch = chrono::Utc::now().timestamp();
                    continue;
                }
                if mtype == "pty_data" || mtype == "pty_exit" {
                    let sid = value.get("session_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let bridges = state.hub.pty_sessions.lock().await;
                    if let Some(bridge) = bridges.get(&sid) {
                        if mtype == "pty_data" {
                            let _ = bridge.tx_browser.send(json!({"type": "output", "data": value.get("data")}).to_string());
                        } else {
                            let _ = bridge.tx_browser.send(json!({"type": "exit", "code": value.get("code")}).to_string());
                        }
                    }
                    if mtype == "pty_exit" {
                        drop(bridges);
                        state.hub.pty_sessions.lock().await.remove(&sid);
                    }
                    continue;
                }
                if mtype == "heartbeat" {
                    let _ = conn.send_json(&json!({"type": "heartbeat_ack", "server_time": now()})).await;
                    let now_ts = chrono::Utc::now().timestamp();
                    if now_ts - last_db_touch >= 10 {
                        let _ = sqlx::query("UPDATE devices SET last_seen_at = ? WHERE id = ?")
                            .bind(now())
                            .bind(&device_id)
                            .execute(&state.pool)
                            .await;
                        last_db_touch = now_ts;
                    }
                    continue;
                }
                if mtype == "log" {
                    // device pushed a local audit/shell event summary -> store in audit_logs (no shell output)
                    if let Some(action) = value.get("action").and_then(|v| v.as_str()) {
                        let detail = value.get("detail").cloned().unwrap_or(json!({}));
                        crate::util::audit(&state.pool, Some(&auth.user_id), action, Some("device"), Some(&device_id), &ip, detail).await;
                    }
                    continue;
                }
            }
            Message::Ping(_) => {}
            Message::Close(_) => break,
            _ => {}
        }
    }

    // Disconnect cleanup
    {
        let mut devices = state.hub.devices.lock().await;
        if let Some(cur) = devices.get(&device_id) {
            if cur.connected_at == conn.connected_at {
                devices.remove(&device_id);
            }
        }
    }
    let ts_off = now();
    let _ = sqlx::query("UPDATE devices SET is_online = 0, last_seen_at = ?, current_route = 'none' WHERE id = ?")
        .bind(&ts_off)
        .bind(&device_id)
        .execute(&state.pool)
        .await;
    let _ = sqlx::query("UPDATE relay_nodes SET status = 'offline', last_offline_at = ? WHERE device_id = ?")
        .bind(&ts_off)
        .bind(&device_id)
        .execute(&state.pool)
        .await;
    let mut bridges = state.hub.pty_sessions.lock().await;
    bridges.retain(|_, b| {
        if b.device_id == device_id {
            let _ = b.tx_browser.send(json!({"type": "exit", "reason": "device_offline"}).to_string());
            false
        } else {
            true
        }
    });
    drop(bridges);
    let _ = crate::util::audit(&state.pool, Some(&auth.user_id), "device.offline", Some("device"), Some(&device_id), &ip, json!({})).await;
    writer.abort();
}

fn sink_direct_send(tx: &mpsc::UnboundedSender<String>, text: String) -> Result<(), ()> {
    tx.send(text).map_err(|_| ())
}

/// Send an encrypted request to a device and await its matching response.
pub async fn device_request(
    state: &AppState,
    conn: &Arc<DeviceConn>,
    mut msg: Value,
    request_id: &str,
    timeout: Duration,
) -> Result<Value, crate::util::ApiError> {
    msg["request_id"] = json!(request_id);
    let (tx, rx) = tokio::sync::oneshot::channel();
    state.hub.pending.lock().await.insert(request_id.to_string(), tx);
    if !conn.send_json(&msg).await {
        state.hub.pending.lock().await.remove(request_id);
        return Err(crate::util::ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "DEVICE_OFFLINE",
            "目标设备连接已断开",
        ));
    }
    match tokio::time::timeout(timeout, rx).await {
        Ok(Ok(val)) => Ok(val),
        Ok(Err(_)) => Err(crate::util::ApiError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            "DEVICE_ERROR",
            "设备响应通道异常",
        )),
        Err(_) => {
            state.hub.pending.lock().await.remove(request_id);
            Err(crate::util::ApiError::new(
                axum::http::StatusCode::GATEWAY_TIMEOUT,
                "DEVICE_TIMEOUT",
                "等待设备执行超时",
            ))
        }
    }
}

pub async fn open_pty_session(
    state: &AppState,
    device_id: &str,
    key_id: &str,
    user_id: &str,
    cols: u16,
    rows: u16,
    shell: Option<String>,
) -> Result<(String, mpsc::UnboundedReceiver<String>), crate::util::ApiError> {
    let conn = {
        let devices = state.hub.devices.lock().await;
        devices.get(device_id).cloned()
    };
    let Some(conn) = conn else {
        return Err(crate::util::ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "DEVICE_OFFLINE",
            "目标设备不在线，无法打开 Web Terminal",
        ));
    };
    let session_id = new_id("pty");
    let (tx_browser, rx_browser) = mpsc::unbounded_channel::<String>();
    {
        let mut bridges = state.hub.pty_sessions.lock().await;
        bridges.insert(
            session_id.clone(),
            PtyBridge {
                device_id: device_id.to_string(),
                user_id: user_id.to_string(),
                key_id: key_id.to_string(),
                tx_browser,
            },
        );
    }
    let sent = conn
        .send_json(&json!({
            "type": "pty_open",
            "session_id": session_id,
            "cols": cols,
            "rows": rows,
            "shell": shell.unwrap_or_default(),
        }))
        .await;
    if !sent {
        state.hub.pty_sessions.lock().await.remove(&session_id);
        return Err(crate::util::ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "DEVICE_OFFLINE",
            "目标设备不在线，无法打开 Web Terminal",
        ));
    }
    Ok((session_id, rx_browser))
}

pub async fn send_pty_frame(state: &AppState, session_id: &str, msg: Value) {
    let device_id = {
        let bridges = state.hub.pty_sessions.lock().await;
        bridges.get(session_id).map(|b| b.device_id.clone())
    };
    let Some(device_id) = device_id else { return; };
    let conn = state.hub.devices.lock().await.get(&device_id).cloned();
    if let Some(conn) = conn {
        conn.send_json(&msg).await;
    }
}

pub async fn close_pty_session(state: &AppState, session_id: &str) {
    let removed = state.hub.pty_sessions.lock().await.remove(session_id);
    if let Some(bridge) = removed {
        let conn = state.hub.devices.lock().await.get(&bridge.device_id).cloned();
        if let Some(conn) = conn {
            conn.send_json(&json!({"type": "pty_close", "session_id": session_id})).await;
        }
    }
}

/// Mark stale devices offline if their heartbeat expired even without clean WS close.
pub async fn offline_sweeper(state: AppState) {
    loop {
        tokio::time::sleep(Duration::from_secs(20)).await;
        let cutoff = (chrono::Utc::now() - chrono::Duration::seconds(60)).to_rfc3339();
        let stale: Vec<String> = sqlx::query_scalar("SELECT id FROM devices WHERE is_online = 1 AND (last_seen_at IS NULL OR last_seen_at < ?)")
            .bind(&cutoff)
            .fetch_all(&state.pool)
            .await
            .unwrap_or_default();
        for did in stale {
            let in_hub = state.hub.devices.lock().await.contains_key(&did);
            if !in_hub {
                let _ = sqlx::query("UPDATE devices SET is_online = 0, current_route = 'none' WHERE id = ?")
                    .bind(&did)
                    .execute(&state.pool)
                    .await;
            }
        }
    }
}

/// Minimal signaling websocket for clients: ping/pong + relay candidate recommendations.
pub async fn signal_ws(
    State(state): State<AppState>,
    ws: WebSocketUpgrade,
) -> Response {
    ws.on_upgrade(move |socket| async move {
        let (mut sink, mut stream) = socket.split();
        while let Some(Ok(msg)) = stream.next().await {
            match msg {
                Message::Text(text) => {
                    let Ok(v) = serde_json::from_str::<Value>(&text) else { continue; };
                    let mtype = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
                    let reply = match mtype {
                        "ping" => json!({"type": "pong", "server_time": now()}),
                        "online" => {
                            let n = state.hub.devices.lock().await.len();
                            json!({"type": "online", "online_devices": n})
                        }
                        _ => json!({"type": "ack"}),
                    };
                    if sink.send(Message::Text(reply.to_string().into())).await.is_err() {
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    })
    .into_response()
}

pub fn device_routes() -> Router<AppState> {
    Router::new()
        .route("/ws/device", get(device_ws))
        .route("/ws/signal", get(signal_ws))
}
