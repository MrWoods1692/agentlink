use axum::extract::{Path, State};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};

use crate::auth::{check_user_banned, AuthUser};
use crate::state::AppState;
use crate::util::{
    audit, b64_decode, banned_body, client_ip, get_setting_value, new_id, now, random_token,
    sanitize_text, sha256_hex, ApiError, ApiResult,
};

#[derive(Clone)]
pub struct KeyAuth {
    pub key_id: String,
    pub user_id: String,
    pub key_plain: String,
    pub device_id: Option<String>,
    pub device_pubkey: Option<Vec<u8>>,
    pub box_pubkey: Option<Vec<u8>>,
    pub acl_mode: String,
    pub key_status: String,
}

pub fn generate_key() -> (String, String, String, String) {
    let mut raw = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut raw);
    let body: String = raw.iter().map(|b| format!("{:02x}", b)).collect();
    let key = format!("al_live_{}", body);
    let hash = sha256_hex(&key);
    let prefix = key.chars().take(12).collect::<String>();
    let last4 = key.chars().rev().take(4).collect::<String>().chars().rev().collect::<String>();
    (key, hash, prefix, last4)
}

pub async fn find_key_by_plain(pool: &SqlitePool, key: &str) -> Result<Option<KeyAuth>, sqlx::Error> {
    let hash = sha256_hex(key.trim());
    let row = sqlx::query(
        "SELECT k.id AS key_id, k.user_id, k.acl_mode, k.status AS key_status,
                d.id AS device_id, d.device_pubkey, d.box_pubkey
         FROM device_keys k LEFT JOIN devices d ON d.key_id = k.id WHERE k.key_hash = ?",
    )
    .bind(&hash)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| KeyAuth {
        key_id: r.get("key_id"),
        user_id: r.get("user_id"),
        key_plain: key.trim().to_string(),
        device_id: r.get("device_id"),
        device_pubkey: r
            .get::<Option<String>, _>("device_pubkey")
            .and_then(|s| b64_decode(&s)),
        box_pubkey: r
            .get::<Option<String>, _>("box_pubkey")
            .and_then(|s| b64_decode(&s)),
        acl_mode: r.get("acl_mode"),
        key_status: r.get("key_status"),
    }))
}

pub async fn authenticate_key(pool: &SqlitePool, headers: &axum::http::HeaderMap) -> ApiResult<KeyAuth> {
    let key = headers
        .get("x-agent-key")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError::unauthorized("INVALID_KEY", "缺少 X-Agent-Key"))?;
    let auth = find_key_by_plain(pool, &key)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::unauthorized("INVALID_KEY", "Key 不存在或已失效"))?;
    check_user_banned(pool, &auth.user_id).await?;
    Ok(auth)
}

pub async fn user_type_row(pool: &SqlitePool, user_id: &str) -> Option<sqlx::sqlite::SqliteRow> {
    sqlx::query(
        "SELECT ut.api_rpm, ut.max_exec_timeout_sec, ut.allow_relay, ut.is_admin_unlimited, u.role
         FROM users u JOIN user_types ut ON ut.id = u.user_type_id WHERE u.id = ?",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
}

pub fn keys_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/keys", get(list_keys).post(create_key))
        .route("/api/v1/keys/{id}", patch(update_key).delete(delete_key))
        .route("/api/v1/keys/{id}/reset", post(reset_key))
        .route("/api/v1/keys/{id}/unbind", post(unbind_key))
        .route("/api/v1/keys/{id}/acl", get(get_acl).put(put_acl))
        .route("/api/v1/keys/{id}/telemetry", get(get_telemetry))
        .route("/api/v1/keys/{id}/logs/pull", post(pull_logs))
        .route("/api/v1/keys/{id}/usage", get(key_usage))
        .route("/api/v1/devices/bind", post(bind_device))
        .route("/api/v1/devices/public-endpoint", post(set_public_endpoint))
        .route("/api/v1/devices/public-endpoint/clear", post(clear_public_endpoint))
        .route("/api/v1/device/overview", get(device_overview))
}

async fn list_keys(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    check_user_banned(&state.pool, &user.user_id).await?;
    let rows = sqlx::query(
        "SELECT k.id, k.remark, k.key_prefix, k.key_last4, k.acl_mode, k.status, k.created_at,
                d.id AS device_id, d.hostname, d.device_type, d.os_info, d.hw_spec_json, d.metrics_json, d.metrics_at,
                d.is_online, d.last_seen_at, d.nat_type, d.lan_ips, d.public_ip, d.current_route,
                d.custom_public_host, d.custom_public_port, d.local_listen_port, d.public_endpoint_verified,
                r.id AS relay_id, r.node_name, r.status AS relay_status, r.congestion_level,
                r.bandwidth_limit_mbps, r.measured_mbps, r.stable_online_seconds,
                r.region_country, r.region_city, r.total_bytes_forwarded
         FROM device_keys k
         LEFT JOIN devices d ON d.key_id = k.id
         LEFT JOIN relay_nodes r ON r.device_id = d.id
         WHERE k.user_id = ? ORDER BY k.created_at DESC",
    )
    .bind(&user.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let mut out = Vec::new();
    for r in rows {
        let online: bool = r.get::<Option<i64>, _>("is_online").unwrap_or(0) != 0;
        let key_status: String = r.get("status");
        let display_status = if key_status == "unbound" {
            "unbound"
        } else if online {
            "online"
        } else {
            "offline"
        };
        // key last seen freshness
        let last_seen: Option<String> = r.get("last_seen_at");
        let online_fresh = online
            && last_seen
                .as_ref()
                .map(|s| s.as_str() > (chrono::Utc::now() - chrono::Duration::seconds(45)).to_rfc3339().as_str())
                .unwrap_or(false);
        let display_status = if online_fresh { display_status } else if key_status == "bound" { "offline" } else { display_status };
        let hw_spec: Value = serde_json::from_str(&r.get::<String, _>("hw_spec_json")).unwrap_or(Value::Null);
        let metrics: Value =
            serde_json::from_str(&r.get::<Option<String>, _>("metrics_json").unwrap_or_default()).unwrap_or(Value::Null);
        let lan_ips: Value = serde_json::from_str(&r.get::<Option<String>, _>("lan_ips").unwrap_or_default()).unwrap_or(json!([]));
        out.push(json!({
            "id": r.get::<String, _>("id"),
            "remark": r.get::<String, _>("remark"),
            "key_display": format!("{}••••{}", r.get::<String, _>("key_prefix"), r.get::<String, _>("key_last4")),
            "key_prefix": r.get::<String, _>("key_prefix"),
            "key_last4": r.get::<String, _>("key_last4"),
            "acl_mode": r.get::<String, _>("acl_mode"),
            "status": display_status,
            "bound": key_status == "bound",
            "created_at": r.get::<String, _>("created_at"),
            "device": r.get::<Option<String>, _>("device_id").map(|did| json!({
                "id": did,
                "hostname": r.get::<Option<String>, _>("hostname"),
                "device_type": r.get::<Option<String>, _>("device_type"),
                "os_info": r.get::<Option<String>, _>("os_info"),
                "hw_spec": hw_spec,
                "metrics": metrics,
                "metrics_at": r.get::<Option<String>, _>("metrics_at"),
                "is_online": online_fresh,
                "last_seen_at": last_seen,
                "nat_type": r.get::<Option<String>, _>("nat_type"),
                "lan_ips": lan_ips,
                "public_ip": r.get::<Option<String>, _>("public_ip"),
                "current_route": r.get::<Option<String>, _>("current_route"),
                "custom_public_host": r.get::<Option<String>, _>("custom_public_host"),
                "custom_public_port": r.get::<Option<i64>, _>("custom_public_port"),
                "local_listen_port": r.get::<Option<i64>, _>("local_listen_port"),
                "public_endpoint_verified": r.get::<Option<i64>, _>("public_endpoint_verified").unwrap_or(0) != 0,
            })),
            "relay_node": r.get::<Option<String>, _>("relay_id").map(|rid| json!({
                "id": rid,
                "node_name": r.get::<Option<String>, _>("node_name"),
                "status": r.get::<Option<String>, _>("relay_status"),
                "congestion_level": r.get::<Option<i64>, _>("congestion_level"),
                "bandwidth_limit_mbps": r.get::<Option<f64>, _>("bandwidth_limit_mbps"),
                "measured_mbps": r.get::<Option<f64>, _>("measured_mbps"),
                "stable_online_seconds": r.get::<Option<i64>, _>("stable_online_seconds"),
                "region_country": r.get::<Option<String>, _>("region_country"),
                "region_city": r.get::<Option<String>, _>("region_city"),
                "total_bytes_forwarded": r.get::<Option<i64>, _>("total_bytes_forwarded"),
            })),
        }));
    }
    Ok(Json(json!({"keys": out})))
}

async fn owned_key(pool: &SqlitePool, key_id: &str, user_id: &str) -> ApiResult<sqlx::sqlite::SqliteRow> {
    let row = sqlx::query("SELECT id, remark, status, acl_mode FROM device_keys WHERE id = ? AND user_id = ?")
        .bind(key_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    row.ok_or_else(|| ApiError::not_found("Key 不存在或无权访问"))
}

#[derive(Deserialize)]
pub struct CreateKeyBody {
    #[serde(default)]
    pub remark: String,
}

async fn create_key(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CreateKeyBody>,
) -> ApiResult<Json<Value>> {
    check_user_banned(&state.pool, &user.user_id).await?;
    if !state.hub.check_rate(&format!("key_create:{}", user.user_id), 60).await {
        return Err(ApiError::too_many("RATE_LIMITED", "生成 Key 过于频繁，请稍后再试"));
    }
    let remark = sanitize_text(&body.remark, 80);
    let (key, hash, prefix, last4) = generate_key();
    let id = new_id("key");
    sqlx::query(
        "INSERT INTO device_keys (id, user_id, key_hash, key_prefix, key_last4, remark, acl_mode, status, created_at)
         VALUES (?, ?, ?, ?, ?, ?, 'allow_all', 'unbound', ?)",
    )
    .bind(&id)
    .bind(&user.user_id)
    .bind(&hash)
    .bind(&prefix)
    .bind(&last4)
    .bind(&remark)
    .bind(now())
    .execute(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "key.create", Some("key"), Some(&id), "local", json!({"remark": remark})).await;
    Ok(Json(json!({
        "id": id,
        "key": key,
        "key_prefix": prefix,
        "key_last4": last4,
        "remark": remark,
        "notice": "Key 仅完整展示一次，请妥善保存"
    })))
}

#[derive(Deserialize)]
pub struct UpdateKeyBody {
    pub remark: String,
}

async fn update_key(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(body): Json<UpdateKeyBody>,
) -> ApiResult<Json<Value>> {
    owned_key(&state.pool, &id, &user.user_id).await?;
    let remark = sanitize_text(&body.remark, 80);
    sqlx::query("UPDATE device_keys SET remark = ? WHERE id = ? AND user_id = ?")
        .bind(&remark)
        .bind(&id)
        .bind(&user.user_id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({"ok": true, "remark": remark})))
}

async fn reset_key(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    owned_key(&state.pool, &id, &user.user_id).await?;
    let (key, hash, prefix, last4) = generate_key();
    let mut tx = state.pool.begin().await.map_err(|e| ApiError::internal(e.to_string()))?;
    let device: Option<(String,)> = sqlx::query_as("SELECT id FROM devices WHERE key_id = ?")
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if let Some((did,)) = &device {
        // kick online device
        if let Some(conn) = state.hub.devices.lock().await.remove(did) {
            let _ = conn.send_json(&json!({"type": "kicked", "reason": "key_reset"})).await;
        }
        sqlx::query("UPDATE relay_nodes SET status = 'offline', device_id = NULL WHERE device_id = ?")
            .bind(did)
            .execute(&mut *tx)
            .await
            .ok();
        sqlx::query("DELETE FROM devices WHERE id = ?")
            .bind(did)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
    }
    sqlx::query("UPDATE device_keys SET key_hash = ?, key_prefix = ?, key_last4 = ?, status = 'unbound' WHERE id = ?")
        .bind(&hash)
        .bind(&prefix)
        .bind(&last4)
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    tx.commit().await.map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "key.reset", Some("key"), Some(&id), "local", json!({})).await;
    Ok(Json(json!({"id": id, "key": key, "key_prefix": prefix, "key_last4": last4, "notice": "旧 Key 已立即失效，请更新所有调用端配置"})))
}

async fn unbind_key(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    owned_key(&state.pool, &id, &user.user_id).await?;
    let device: Option<(String,)> = sqlx::query_as("SELECT id FROM devices WHERE key_id = ?")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if let Some((did,)) = device {
        if let Some(conn) = state.hub.devices.lock().await.remove(&did) {
            let _ = conn.send_json(&json!({"type": "kicked", "reason": "device_unbound"})).await;
        }
        sqlx::query("UPDATE relay_nodes SET status = 'offline', device_id = NULL WHERE device_id = ?")
            .bind(&did)
            .execute(&state.pool)
            .await
            .ok();
        sqlx::query("DELETE FROM devices WHERE id = ?")
            .bind(&did)
            .execute(&state.pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
    }
    sqlx::query("UPDATE device_keys SET status = 'unbound' WHERE id = ?")
        .bind(&id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "key.unbind", Some("key"), Some(&id), "local", json!({})).await;
    Ok(Json(json!({"ok": true})))
}

async fn delete_key(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    owned_key(&state.pool, &id, &user.user_id).await?;
    let device: Option<(String,)> = sqlx::query_as("SELECT id FROM devices WHERE key_id = ?")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if let Some((did,)) = device {
        if let Some(conn) = state.hub.devices.lock().await.remove(&did) {
            let _ = conn.send_json(&json!({"type": "kicked", "reason": "key_deleted"})).await;
        }
    }
    sqlx::query("DELETE FROM device_keys WHERE id = ? AND user_id = ?")
        .bind(&id)
        .bind(&user.user_id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "key.delete", Some("key"), Some(&id), "local", json!({})).await;
    Ok(Json(json!({"ok": true})))
}

async fn get_acl(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let key = owned_key(&state.pool, &id, &user.user_id).await?;
    let mode: String = key.get("acl_mode");
    let allowed: Vec<(String,)> = sqlx::query_as("SELECT allowed_caller_key_id FROM key_acl_rules WHERE target_key_id = ?")
        .bind(&id)
        .fetch_all(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let candidates = sqlx::query(
        "SELECT k.id, k.remark, k.status, k.key_prefix, k.key_last4, d.hostname, d.is_online
         FROM device_keys k LEFT JOIN devices d ON d.key_id = k.id
         WHERE k.user_id = ? AND k.id != ? ORDER BY k.created_at DESC",
    )
    .bind(&user.user_id)
    .bind(&id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let cand_json: Vec<Value> = candidates
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String, _>("id"),
                "remark": r.get::<String, _>("remark"),
                "key_display": format!("{}••••{}", r.get::<String, _>("key_prefix"), r.get::<String, _>("key_last4")),
                "status": r.get::<String, _>("status"),
                "hostname": r.get::<Option<String>, _>("hostname"),
                "is_online": r.get::<Option<i64>, _>("is_online").unwrap_or(0) != 0,
            })
        })
        .collect();
    Ok(Json(json!({
        "key_id": id,
        "mode": mode,
        "allowed_caller_key_ids": allowed.into_iter().map(|(s,)| s).collect::<Vec<_>>(),
        "candidates": cand_json,
    })))
}

#[derive(Deserialize)]
pub struct PutAclBody {
    pub mode: String,
    #[serde(default)]
    pub allowed_caller_key_ids: Vec<String>,
}

async fn put_acl(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(body): Json<PutAclBody>,
) -> ApiResult<Json<Value>> {
    owned_key(&state.pool, &id, &user.user_id).await?;
    if body.mode != "allow_all" && body.mode != "allow_list" {
        return Err(ApiError::bad_request("INVALID_ACL_MODE", "ACL 模式仅支持 allow_all 或 allow_list"));
    }
    if body.mode == "allow_list" && body.allowed_caller_key_ids.is_empty() {
        return Err(ApiError::bad_request("ACL_LIST_EMPTY", "开启白名单模式时至少选择一个允许的调用端 Key"));
    }
    let mut tx = state.pool.begin().await.map_err(|e| ApiError::internal(e.to_string()))?;
    sqlx::query("UPDATE device_keys SET acl_mode = ? WHERE id = ? AND user_id = ?")
        .bind(&body.mode)
        .bind(&id)
        .bind(&user.user_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    sqlx::query("DELETE FROM key_acl_rules WHERE target_key_id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let mut saved = Vec::new();
    if body.mode == "allow_list" {
        for cid in &body.allowed_caller_key_ids {
            if cid == &id {
                continue;
            }
            let exists: Option<(String,)> =
                sqlx::query_as("SELECT id FROM device_keys WHERE id = ? AND user_id = ?")
                    .bind(cid)
                    .bind(&user.user_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|e| ApiError::internal(e.to_string()))?;
            if exists.is_some() {
                sqlx::query("INSERT OR IGNORE INTO key_acl_rules (id, target_key_id, allowed_caller_key_id, created_at) VALUES (?, ?, ?, ?)")
                    .bind(new_id("acl"))
                    .bind(&id)
                    .bind(cid)
                    .bind(now())
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| ApiError::internal(e.to_string()))?;
                saved.push(cid.clone());
            }
        }
    }
    tx.commit().await.map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "key.acl_update", Some("key"), Some(&id), "local", json!({"mode": body.mode, "allowed": saved})).await;
    Ok(Json(json!({"ok": true, "mode": body.mode, "allowed_caller_key_ids": saved})))
}

async fn get_telemetry(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    owned_key(&state.pool, &id, &user.user_id).await?;
    let row = sqlx::query(
        "SELECT d.metrics_json, d.metrics_at, d.is_online, d.last_seen_at, d.current_route, d.hw_spec_json
         FROM devices d WHERE d.key_id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let Some(r) = row else {
        return Ok(Json(json!({"online": false, "metrics": null, "hw_spec": null})));
    };
    let metrics: Value = serde_json::from_str(&r.get::<String, _>("metrics_json")).unwrap_or(Value::Null);
    let hw: Value = serde_json::from_str(&r.get::<String, _>("hw_spec_json")).unwrap_or(Value::Null);
    Ok(Json(json!({
        "online": r.get::<i64, _>("is_online") != 0,
        "metrics": metrics,
        "metrics_at": r.get::<Option<String>, _>("metrics_at"),
        "last_seen_at": r.get::<Option<String>, _>("last_seen_at"),
        "current_route": r.get::<String, _>("current_route"),
        "hw_spec": hw,
    })))
}

#[derive(Deserialize)]
pub struct PullLogsBody {
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default = "default_limit")]
    pub limit: i64,
    #[serde(default)]
    pub offset: i64,
    #[serde(default)]
    pub query: String,
}

fn default_category() -> String {
    "shell".to_string()
}
fn default_limit() -> i64 {
    100
}

async fn pull_logs(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(body): Json<PullLogsBody>,
) -> ApiResult<Json<Value>> {
    check_user_banned(&state.pool, &user.user_id).await?;
    let row = sqlx::query(
        "SELECT k.id, d.id AS device_id, d.is_online FROM device_keys k LEFT JOIN devices d ON d.key_id = k.id WHERE k.id = ? AND k.user_id = ?",
    )
    .bind(&id)
    .bind(&user.user_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .ok_or_else(|| ApiError::not_found("Key 不存在或无权访问"))?;
    let device_id: Option<String> = row.get("device_id");
    let Some(device_id) = device_id else {
        return Err(ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "DEVICE_OFFLINE",
            "设备尚未接入，无法从本地实时拉取日志",
        ));
    };
    let some_conn = state.hub.devices.lock().await.get(&device_id).cloned();
    let Some(conn) = some_conn else {
        return Err(ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "DEVICE_OFFLINE",
            "设备当前离线，无法从本地实时拉取日志",
        ));
    };
    let request_id = new_id("log");
    let (tx, rx) = tokio::sync::oneshot::channel();
    state.hub.pending.lock().await.insert(request_id.clone(), tx);
    let sent = conn
        .send_json(&json!({
            "type": "logs_pull",
            "request_id": request_id,
            "category": sanitize_text(&body.category, 20),
            "limit": body.limit.clamp(1, 500),
            "offset": body.offset.max(0),
            "query": sanitize_text(&body.query, 100),
        }))
        .await;
    if !sent {
        state.hub.pending.lock().await.remove(&request_id);
        return Err(ApiError::new(
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            "DEVICE_OFFLINE",
            "设备当前离线，无法从本地实时拉取日志",
        ));
    }
    match tokio::time::timeout(std::time::Duration::from_secs(15), rx).await {
        Ok(Ok(val)) => Ok(Json(val)),
        _ => {
            state.hub.pending.lock().await.remove(&request_id);
            Err(ApiError::new(
                axum::http::StatusCode::GATEWAY_TIMEOUT,
                "DEVICE_TIMEOUT",
                "从设备本地拉取日志超时",
            ))
        }
    }
}

async fn key_usage(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    owned_key(&state.pool, &id, &user.user_id).await?;
    let rows = sqlx::query(
        "SELECT action, ip, detail_json, created_at FROM audit_logs
         WHERE (target_type = 'key' AND target_id = ?) OR (target_type = 'device' AND target_id IN (SELECT id FROM devices WHERE key_id = ?))
         ORDER BY created_at DESC LIMIT 60",
    )
    .bind(&id)
    .bind(&id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let logs: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "action": r.get::<String, _>("action"),
                "ip": r.get::<Option<String>, _>("ip"),
                "detail": serde_json::from_str::<Value>(&r.get::<String, _>("detail_json")).unwrap_or(Value::Null),
                "created_at": r.get::<String, _>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!({"usage": logs})))
}

// ---------------------------------------------------------------------------
// CLI device binding
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct BindDeviceBody {
    pub key: String,
    pub machine_fingerprint: String,
    pub device_pubkey: String,
    #[serde(default)]
    pub box_pubkey: String,
    #[serde(default)]
    pub hostname: String,
    #[serde(default)]
    pub device_type: String,
    #[serde(default)]
    pub os_info: String,
    #[serde(default)]
    pub hw_spec: Value,
    #[serde(default)]
    pub nat_type: String,
    #[serde(default)]
    pub lan_ips: Vec<String>,
    #[serde(default)]
    pub public_ip: String,
    #[serde(default)]
    pub local_listen_port: Option<i64>,
}

async fn bind_device(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(body): Json<BindDeviceBody>,
) -> ApiResult<Json<Value>> {
    let ip = client_ip(&headers);
    let auth = find_key_by_plain(&state.pool, &body.key)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::unauthorized("INVALID_KEY", "Key 不存在或已失效"))?;
    check_user_banned(&state.pool, &auth.user_id).await?;
    let pubkey_bytes = b64_decode(&body.device_pubkey)
        .ok_or_else(|| ApiError::bad_request("INVALID_PUBKEY", "设备公钥格式无效"))?;
    if pubkey_bytes.len() != 32 {
        return Err(ApiError::bad_request("INVALID_PUBKEY", "设备公钥必须为 32 字节 Ed25519 公钥"));
    }
    let box_bytes = if body.box_pubkey.is_empty() {
        Vec::new()
    } else {
        b64_decode(&body.box_pubkey).ok_or_else(|| ApiError::bad_request("INVALID_PUBKEY", "加密公钥格式无效"))?
    };
    if !box_bytes.is_empty() && box_bytes.len() != 32 {
        return Err(ApiError::bad_request("INVALID_PUBKEY", "X25519 公钥必须为 32 字节"));
    }
    let fingerprint = sanitize_text(&body.machine_fingerprint, 128);
    if fingerprint.len() < 8 {
        return Err(ApiError::bad_request("INVALID_FINGERPRINT", "机器指纹无效"));
    }
    let existing = sqlx::query("SELECT id, machine_fingerprint FROM devices WHERE key_id = ?")
        .bind(&auth.key_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let ts = now();
    let device_id = if let Some(r) = existing {
        let did: String = r.get("id");
        let stored_fp: String = r.get("machine_fingerprint");
        if stored_fp != fingerprint {
            audit(&state.pool, Some(&auth.user_id), "device.bind_rejected", Some("key"), Some(&auth.key_id), &ip, json!({"reason": "key_bound_other_machine"})).await;
            return Err(ApiError::conflict(
                "KEY_BOUND",
                "该 Key 已绑定其他设备，严格 1:1 绑定；请在控制台解绑或重置 Key 后再试",
            ));
        }
        sqlx::query(
            "UPDATE devices SET device_pubkey = ?, box_pubkey = ?, hostname = ?, device_type = ?, os_info = ?, hw_spec_json = ?, nat_type = ?, lan_ips = ?, public_ip = ?, local_listen_port = ?, last_seen_at = ? WHERE id = ?",
        )
        .bind(&body.device_pubkey)
        .bind(if box_bytes.is_empty() { None } else { Some(body.box_pubkey.clone()) })
        .bind(sanitize_text(&body.hostname, 64))
        .bind(sanitize_text(&body.device_type, 32))
        .bind(sanitize_text(&body.os_info, 160))
        .bind(body.hw_spec.to_string())
        .bind(sanitize_text(&body.nat_type, 32))
        .bind(serde_json::to_string(&body.lan_ips).unwrap_or_else(|_| "[]".into()))
        .bind(sanitize_text(&body.public_ip, 64))
        .bind(body.local_listen_port)
        .bind(&ts)
        .bind(&did)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
        did
    } else {
        let did = new_id("dev");
        sqlx::query(
            "INSERT INTO devices (id, key_id, machine_fingerprint, device_pubkey, box_pubkey, hostname, device_type, os_info, hw_spec_json, is_online, last_seen_at, nat_type, lan_ips, public_ip, local_listen_port, current_route, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?, ?, 'none', ?)",
        )
        .bind(&did)
        .bind(&auth.key_id)
        .bind(&fingerprint)
        .bind(&body.device_pubkey)
        .bind(&body.box_pubkey)
        .bind(sanitize_text(&body.hostname, 64))
        .bind(if body.device_type.trim().is_empty() { "desktop".to_string() } else { sanitize_text(&body.device_type, 32) })
        .bind(sanitize_text(&body.os_info, 160))
        .bind(body.hw_spec.to_string())
        .bind(&ts)
        .bind(sanitize_text(&body.nat_type, 32))
        .bind(serde_json::to_string(&body.lan_ips).unwrap_or_else(|_| "[]".into()))
        .bind(sanitize_text(&body.public_ip, 64))
        .bind(body.local_listen_port)
        .bind(&ts)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
        did
    };
    sqlx::query("UPDATE device_keys SET status = 'bound' WHERE id = ?")
        .bind(&auth.key_id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&auth.user_id), "device.bind", Some("key"), Some(&auth.key_id), &ip, json!({"hostname": body.hostname, "device_type": body.device_type})).await;
    let admin_email = crate::util::admin_contact_email(&state.pool).await;
    let _ = admin_email;
    let ut = user_type_row(&state.pool, &auth.user_id).await;
    let allow_relay = ut.as_ref().map(|r| r.get::<i64, _>("allow_relay") != 0).unwrap_or(true);
    Ok(Json(json!({
        "device_id": device_id,
        "key_id": auth.key_id,
        "acl_mode": auth.acl_mode,
        "allow_relay": allow_relay,
        "bound_at": ts,
        "server_time": now(),
    })))
}

// Keep unused import warning-free for helper re-exports used elsewhere
#[allow(dead_code)]
fn _touch() -> String {
    random_token(4)
}

pub fn _device_overview_routes_hint() {}

async fn device_overview(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Value>> {
    let auth = authenticate_key(&state.pool, &headers).await?;
    let key_row = sqlx::query(
        "SELECT k.id, k.remark, k.key_prefix, k.key_last4, k.acl_mode, k.status, k.created_at,
                u.nickname, u.primary_email, u.role, u.status AS user_status, u.user_type_id,
                ut.name AS user_type_name, ut.allow_relay, ut.max_exec_timeout_sec, ut.api_rpm,
                d.id AS device_id, d.is_online, d.last_seen_at, d.current_route
         FROM device_keys k JOIN users u ON u.id = k.user_id
         LEFT JOIN user_types ut ON ut.id = u.user_type_id
         LEFT JOIN devices d ON d.key_id = k.id
         WHERE k.id = ?",
    )
    .bind(&auth.key_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .ok_or_else(|| ApiError::not_found("Key 不存在"))?;
    let callers = sqlx::query(
        "SELECT k.id, k.remark, k.key_prefix, k.key_last4, d.hostname
         FROM key_acl_rules r JOIN device_keys k ON k.id = r.allowed_caller_key_id
         LEFT JOIN devices d ON d.key_id = k.id
         WHERE r.target_key_id = ?",
    )
    .bind(&auth.key_id)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    let caller_list: Vec<Value> = callers
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String, _>("id"),
                "remark": r.get::<String, _>("remark"),
                "key_display": format!("{}••••{}", r.get::<String, _>("key_prefix"), r.get::<String, _>("key_last4")),
                "hostname": r.get::<Option<String>, _>("hostname"),
            })
        })
        .collect();
    let now_ts = now();
    let user_type_id: Option<i64> = key_row.get("user_type_id");
    let ann_rows = sqlx::query(
        "SELECT id, title, content_md, category, level, placements_json, is_pinned, publish_at, created_at
         FROM announcements
         WHERE status = 'published'
           AND (publish_at IS NULL OR publish_at <= ?) AND (expire_at IS NULL OR expire_at > ?)
           AND (target_scope IN ('all','authenticated') OR (target_scope = 'user_type' AND target_user_type_id = ?))
         ORDER BY is_pinned DESC, created_at DESC LIMIT 20",
    )
    .bind(&now_ts)
    .bind(&now_ts)
    .bind(user_type_id)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    let announcements: Vec<Value> = ann_rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String, _>("id"),
                "title": r.get::<String, _>("title"),
                "content_md": r.get::<String, _>("content_md"),
                "category": r.get::<String, _>("category"),
                "level": r.get::<String, _>("level"),
                "placements": serde_json::from_str::<Value>(&r.get::<String, _>("placements_json")).unwrap_or(json!([])),
                "is_pinned": r.get::<i64, _>("is_pinned") != 0,
                "publish_at": r.get::<Option<String>, _>("publish_at"),
                "created_at": r.get::<String, _>("created_at"),
            })
        })
        .collect();
    let device_id: Option<String> = key_row.get("device_id");
    let relay_rows = if let Some(did) = &device_id {
        sqlx::query(
            "SELECT id, node_name, status, region_country, region_city, bandwidth_limit_mbps, measured_mbps, congestion_level,
                    region_scarcity_factor, stability_factor, stable_online_seconds, total_bytes_forwarded,
                    (SELECT COALESCE(SUM(CAST(contribution_score AS REAL)),0.0) FROM relay_traffic_daily t WHERE t.relay_node_id = relay_nodes.id) AS total_contribution,
                    (SELECT COALESCE(SUM(CAST(contribution_score AS REAL)),0.0) FROM relay_traffic_daily t WHERE t.relay_node_id = relay_nodes.id AND t.stat_date = ?) AS today_contribution,
                    (SELECT COALESCE(SUM(valid_bytes_forwarded),0) FROM relay_traffic_daily t WHERE t.relay_node_id = relay_nodes.id AND t.stat_date >= ?) AS month_valid_bytes
             FROM relay_nodes WHERE device_id = ?",
        )
        .bind(chrono::Utc::now().format("%Y-%m-%d").to_string())
        .bind(chrono::Utc::now().format("%Y-%m-01").to_string())
        .bind(did)
        .fetch_all(&state.pool)
        .await
        .unwrap_or_default()
    } else {
        Vec::new()
    };
    let relays: Vec<Value> = relay_rows
        .iter()
        .map(|r| {
            let congestion: i64 = r.get("congestion_level");
            json!({
                "id": r.get::<String, _>("id"),
                "node_name": r.get::<String, _>("node_name"),
                "status": r.get::<String, _>("status"),
                "region_country": r.get::<String, _>("region_country"),
                "region_city": r.get::<String, _>("region_city"),
                "bandwidth_limit_mbps": r.get::<f64, _>("bandwidth_limit_mbps"),
                "measured_mbps": r.get::<f64, _>("measured_mbps"),
                "congestion_level": congestion,
                "congestion_label": if congestion >= 80 { "拥挤" } else if congestion >= 45 { "适中" } else { "空闲" },
                "region_scarcity_factor": r.get::<f64, _>("region_scarcity_factor"),
                "stability_factor": r.get::<f64, _>("stability_factor"),
                "stable_online_seconds": r.get::<i64, _>("stable_online_seconds"),
                "total_bytes_forwarded": r.get::<i64, _>("total_bytes_forwarded"),
                "total_contribution": r.get::<f64, _>("total_contribution"),
                "today_contribution": r.get::<f64, _>("today_contribution"),
                "month_valid_bytes": r.get::<i64, _>("month_valid_bytes"),
            })
        })
        .collect();
    let alerts = sqlx::query(
        "SELECT action, ip, detail_json, created_at FROM audit_logs
         WHERE target_id = ? AND action IN ('acl.denied','agent.exec') ORDER BY created_at DESC LIMIT 8",
    )
    .bind(&auth.key_id)
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    let alert_list: Vec<Value> = alerts
        .iter()
        .map(|r| {
            json!({
                "action": r.get::<String, _>("action"),
                "ip": r.get::<Option<String>, _>("ip"),
                "detail": serde_json::from_str::<Value>(&r.get::<String, _>("detail_json")).unwrap_or(Value::Null),
                "created_at": r.get::<String, _>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!({
        "owner": {
            "nickname": key_row.get::<String, _>("nickname"),
            "email": key_row.get::<String, _>("primary_email"),
            "role": key_row.get::<String, _>("role"),
            "user_type_name": key_row.get::<Option<String>, _>("user_type_name"),
            "allow_relay": key_row.get::<Option<i64>, _>("allow_relay").unwrap_or(1) != 0,
            "max_exec_timeout_sec": key_row.get::<Option<i64>, _>("max_exec_timeout_sec").unwrap_or(300),
            "api_rpm": key_row.get::<Option<i64>, _>("api_rpm").unwrap_or(0),
        },
        "account": { "status": key_row.get::<String, _>("user_status") },
        "key": {
            "id": key_row.get::<String, _>("id"),
            "remark": key_row.get::<String, _>("remark"),
            "key_display": format!("{}••••{}", key_row.get::<String, _>("key_prefix"), key_row.get::<String, _>("key_last4")),
            "acl_mode": key_row.get::<String, _>("acl_mode"),
            "status": key_row.get::<String, _>("status"),
            "created_at": key_row.get::<String, _>("created_at"),
            "allowed_callers": caller_list,
        },
        "announcements": announcements,
        "relay_nodes": relays,
        "recent_events": alert_list,
        "admin_contact_email": crate::util::admin_contact_email(&state.pool).await,
        "server_time": now(),
    })))
}

#[cfg(test)]
mod tests {
    use super::owned_key;
    use sqlx::sqlite::SqlitePoolOptions;

    #[tokio::test]
    async fn owned_key_includes_acl_mode_for_acl_read() {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::query("CREATE TABLE device_keys (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, remark TEXT, status TEXT NOT NULL, acl_mode TEXT NOT NULL)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO device_keys VALUES (?, ?, ?, ?, ?)")
            .bind("key_test")
            .bind("user_test")
            .bind("test key")
            .bind("unbound")
            .bind("allow_list")
            .execute(&pool)
            .await
            .unwrap();
        let key = owned_key(&pool, "key_test", "user_test").await.unwrap();
        let mode: String = sqlx::Row::get(&key, "acl_mode");
        assert_eq!(mode, "allow_list");
    }
}

fn ip_is_blocked(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (o[0] == 100 && (64..=127).contains(&o[1]))
        }
        std::net::IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

#[derive(Deserialize)]
pub struct PublicEndpointBody {
    pub host: String,
    pub external_port: u16,
    #[serde(default)]
    pub local_port: u16,
    #[serde(default)]
    pub proto: String,
}

async fn set_public_endpoint(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(body): Json<PublicEndpointBody>,
) -> ApiResult<Json<Value>> {
    let auth = authenticate_key(&state.pool, &headers).await?;
    let ip = client_ip(&headers);
    let device_id = auth
        .device_id
        .clone()
        .ok_or_else(|| ApiError::bad_request("DEVICE_NOT_BOUND", "请先完成设备绑定"))?;
    if !state.hub.check_rate(&format!("pubprobe:{}", auth.key_id), 6).await {
        return Err(ApiError::too_many("RATE_LIMITED", "公网入口探测过于频繁，请稍后再试"));
    }
    let host = body.host.trim().trim_start_matches('[').trim_end_matches(']').to_string();
    if host.is_empty()
        || host.len() > 253
        || !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == ':')
    {
        return Err(ApiError::bad_request("INVALID_HOST", "公网地址格式无效（支持 IPv4 / IPv6 / 域名）"));
    }
    if body.external_port == 0 {
        return Err(ApiError::bad_request("INVALID_PORT", "公网映射端口无效"));
    }
    let proto = if body.proto == "udp" || body.proto == "both" { body.proto.clone() } else { "tcp".to_string() };
    let allow_private = matches!(std::env::var("AGENTLINK_ALLOW_PRIVATE_PROBE").as_deref(), Ok("1") | Ok("true"));
    // SSRF guard: resolve and reject private / loopback / link-local / metadata / CGNAT destinations
    let blocked_host = host.eq_ignore_ascii_case("localhost") || host.ends_with(".local") || host == "metadata.google.internal";
    let mut resolved: Vec<std::net::SocketAddr> = Vec::new();
    if let Ok(ip_addr) = host.parse::<std::net::IpAddr>() {
        if ip_is_blocked(ip_addr) && !allow_private {
            return Err(ApiError::bad_request("SSRF_BLOCKED", "安全探测拒绝内网、回环与云元数据地址"));
        }
        resolved.push(std::net::SocketAddr::new(ip_addr, body.external_port));
    } else {
        if blocked_host && !allow_private {
            return Err(ApiError::bad_request("SSRF_BLOCKED", "安全探测拒绝内网、回环与云元数据地址"));
        }
        let addrs = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            tokio::net::lookup_host((host.as_str(), body.external_port)),
        )
        .await
        .map_err(|_| ApiError::bad_request("DNS_TIMEOUT", "域名解析超时"))?
        .map_err(|_| ApiError::bad_request("DNS_FAILED", "域名解析失败"))?
        .collect::<Vec<_>>();
        if addrs.is_empty() {
            return Err(ApiError::bad_request("DNS_FAILED", "域名未解析到任何地址"));
        }
        if !allow_private && addrs.iter().any(|a| ip_is_blocked(a.ip())) {
            return Err(ApiError::bad_request("SSRF_BLOCKED", "域名解析到内网/回环地址，已拒绝探测"));
        }
        resolved = addrs;
    }
    let (verified, message) = if proto == "udp" || proto == "both" {
        // UDP has no handshake, so it cannot be used as proof of public reachability.
        let sock = tokio::net::UdpSocket::bind("0.0.0.0:0").await.map_err(|e| ApiError::internal(e.to_string()))?;
        let _ = sock.send_to(b"agentlink-probe", (host.as_str(), body.external_port)).await;
        (false, "UDP 无法确认入站可达性，请配置并验证 TCP 端口映射后再开启中继".to_string())
    } else {
        let mut ok = false;
        for addr in resolved.iter().take(4) {
            if let Ok(Ok(_stream)) = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                tokio::net::TcpStream::connect(*addr),
            )
            .await
            {
                ok = true;
                break;
            }
        }
        if ok {
            (true, "入站 TCP 连通性探测通过".to_string())
        } else {
            (false, "入站连通性探测失败：目标端口不可达或防火墙未放行".to_string())
        }
    };
    sqlx::query(
        "UPDATE devices SET custom_public_host = ?, custom_public_port = ?, local_listen_port = ?, public_endpoint_verified = ? WHERE id = ?",
    )
    .bind(&host)
    .bind(body.external_port as i64)
    .bind(if body.local_port > 0 { Some(body.local_port as i64) } else { None })
    .bind(if verified { 1 } else { 0 })
    .bind(&device_id)
    .execute(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&auth.user_id), "device.public_endpoint_verify", Some("key"), Some(&auth.key_id), &ip, json!({
        "host": host, "external_port": body.external_port, "local_port": body.local_port, "proto": proto, "verified": verified
    })).await;
    Ok(Json(json!({
        "ok": true,
        "verified": verified,
        "message": message,
        "host": host,
        "external_port": body.external_port,
        "local_port": if body.local_port > 0 { body.local_port } else { 0 },
        "proto": proto,
    })))
}

async fn clear_public_endpoint(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Value>> {
    let auth = authenticate_key(&state.pool, &headers).await?;
    if let Some(device_id) = &auth.device_id {
        sqlx::query("UPDATE devices SET custom_public_host = '', custom_public_port = NULL, public_endpoint_verified = 0 WHERE id = ?")
            .bind(device_id)
            .execute(&state.pool)
            .await
            .ok();
    }
    Ok(Json(json!({"ok": true})))
}
