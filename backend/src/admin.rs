use axum::extract::{Path, Query, State};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sqlx::Row;

use crate::auth::{require_admin, require_superadmin, AuthUser};
use crate::state::AppState;
use crate::util::{
    audit, client_ip, email_domain, get_setting_value, is_valid_email, new_id, now, sanitize_markdown,
    sanitize_text, set_setting, ApiError, ApiResult,
};

pub fn admin_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/overview", get(overview))
        .route("/api/v1/admin/users", get(list_users))
        .route("/api/v1/admin/users/{id}", get(user_detail))
        .route("/api/v1/admin/users/{id}/ban", post(ban_user))
        .route("/api/v1/admin/users/{id}/unban", post(unban_user))
        .route("/api/v1/admin/users/{id}/kick", post(kick_user))
        .route("/api/v1/admin/users/{id}/type", put(set_user_type))
        .route("/api/v1/admin/users/{id}/role", put(set_user_role))
        .route("/api/v1/admin/keys/{id}/unbind", post(admin_unbind_key))
        .route("/api/v1/admin/user-types", get(list_user_types).post(create_user_type))
        .route("/api/v1/admin/user-types/{id}", put(update_user_type).delete(delete_user_type))
        .route("/api/v1/admin/settings", get(get_settings).put(put_settings))
        .route("/api/v1/admin/registrations", get(list_registrations))
        .route("/api/v1/admin/registrations/{id}/approve", post(approve_registration))
        .route("/api/v1/admin/registrations/{id}/reject", post(reject_registration))
        .route("/api/v1/admin/pages", get(list_pages))
        .route("/api/v1/admin/pages/{slug}", put(save_page))
        .route("/api/v1/admin/announcements", get(list_admin_announcements).post(create_announcement))
        .route("/api/v1/admin/announcements/{id}", put(update_announcement).delete(delete_announcement))
        .route("/api/v1/admin/announcements/{id}/status", post(set_announcement_status))
        .route("/api/v1/admin/relays", get(admin_list_relays))
        .route("/api/v1/admin/relays/{id}/disable", post(admin_disable_relay))
        .route("/api/v1/admin/relays/{id}/enable", post(admin_enable_relay))
        .route("/api/v1/admin/relays/{id}", delete(admin_delete_relay))
        .route("/api/v1/admin/audit", get(list_audit))
}

fn parse_page(v: Value) -> (i64, i64) {
    let page = v.get("page").and_then(|x| x.as_str()).and_then(|s| s.parse().ok()).unwrap_or(1).max(1);
    let per = v.get("per_page").and_then(|x| x.as_str()).and_then(|s| s.parse().ok()).unwrap_or(50).clamp(1, 200);
    (page, per)
}

async fn overview(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let total_users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users").fetch_one(&state.pool).await.unwrap_or(0);
    let banned_users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE status = 'banned'").fetch_one(&state.pool).await.unwrap_or(0);
    let total_keys: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM device_keys").fetch_one(&state.pool).await.unwrap_or(0);
    let bound_keys: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM device_keys WHERE status = 'bound'").fetch_one(&state.pool).await.unwrap_or(0);
    let cutoff = (chrono::Utc::now() - chrono::Duration::seconds(60)).to_rfc3339();
    let online_devices: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM devices WHERE is_online = 1 AND last_seen_at >= ?")
        .bind(&cutoff).fetch_one(&state.pool).await.unwrap_or(0);
    let online_relays: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_nodes WHERE status = 'online'").fetch_one(&state.pool).await.unwrap_or(0);
    let official_relays: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_nodes WHERE is_official = 1 AND status = 'online'").fetch_one(&state.pool).await.unwrap_or(0);
    let community_relays: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_nodes WHERE is_official = 0 AND status = 'online'").fetch_one(&state.pool).await.unwrap_or(0);
    let relay_bandwidth: f64 = sqlx::query_scalar("SELECT COALESCE(SUM(CAST(measured_mbps AS REAL)),0.0) FROM relay_nodes WHERE status = 'online'").fetch_one(&state.pool).await.unwrap_or(0.0);
    let admins: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role IN ('admin','superadmin')").fetch_one(&state.pool).await.unwrap_or(0);
    let pending_registrations: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM registration_requests WHERE status = 'pending'")
            .fetch_one(&state.pool)
            .await
            .unwrap_or(0);
    let rows = sqlx::query(
        "SELECT stat_date, SUM(raw_bytes_forwarded) AS raw, SUM(valid_bytes_forwarded) AS valid,
                SUM(self_transfer_excluded_bytes) AS excluded, COALESCE(SUM(CAST(contribution_score AS REAL)), 0.0) AS score
         FROM relay_traffic_daily WHERE stat_date >= ? GROUP BY stat_date ORDER BY stat_date ASC",
    )
    .bind((chrono::Utc::now() - chrono::Duration::days(13)).format("%Y-%m-%d").to_string())
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    let trend: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "date": r.get::<String, _>("stat_date"),
                "raw_bytes": r.get::<i64, _>("raw"),
                "valid_bytes": r.get::<i64, _>("valid"),
                "excluded_bytes": r.get::<i64, _>("excluded"),
                "score": r.get::<f64, _>("score"),
            })
        })
        .collect();
    let recent_rows = sqlx::query(
        "SELECT a.action, a.target_type, a.target_id, a.ip, a.detail_json, a.created_at, u.nickname AS actor_nickname
         FROM audit_logs a LEFT JOIN users u ON u.id = a.actor_user_id ORDER BY a.created_at DESC LIMIT 12",
    )
    .fetch_all(&state.pool)
    .await
    .unwrap_or_default();
    let recent_audit: Vec<Value> = recent_rows
        .iter()
        .map(|r| json!({
            "action": r.get::<String, _>("action"),
            "target_type": r.get::<Option<String>, _>("target_type"),
            "target_id": r.get::<Option<String>, _>("target_id"),
            "ip": r.get::<Option<String>, _>("ip"),
            "detail": serde_json::from_str::<Value>(&r.get::<String, _>("detail_json")).unwrap_or(Value::Null),
            "created_at": r.get::<String, _>("created_at"),
            "actor_nickname": r.get::<Option<String>, _>("actor_nickname"),
        }))
        .collect();
    Ok(Json(json!({
        "total_users": total_users,
        "banned_users": banned_users,
        "total_keys": total_keys,
        "bound_keys": bound_keys,
        "online_devices": online_devices,
        "online_relays": online_relays,
        "official_relays": official_relays,
        "community_relays": community_relays,
        "relay_bandwidth_mbps": (relay_bandwidth * 10.0).round() / 10.0,
        "admins": admins,
        "pending_registrations": pending_registrations,
        "traffic_trend": trend,
        "recent_audit": recent_audit,
        "server_time": now(),
    })))
}

#[derive(Deserialize)]
pub struct UserListQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub user_type_id: String,
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub per_page: String,
}

async fn list_users(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<UserListQuery>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let (page, per) = parse_page(json!({"page": q.page, "per_page": q.per_page}));
    let search = format!("%{}%", q.q.trim());
    let status_filter = q.status.trim().to_string();
    let type_id: Option<i64> = q.user_type_id.trim().parse().ok();
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM users u WHERE (? = '' OR u.nickname LIKE ? OR u.primary_email LIKE ?)
           AND (? = '' OR u.status = ?) AND (? IS NULL OR u.user_type_id = ?)",
    )
    .bind(&status_filter)
    .bind(&search)
    .bind(&search)
    .bind(&status_filter)
    .bind(&status_filter)
    .bind(type_id)
    .bind(type_id)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);
    let rows = sqlx::query(
        "SELECT u.id, u.primary_email, u.nickname, u.avatar_url, u.role, u.status, u.ban_reason, u.banned_until, u.created_at,
                u.user_type_id, ut.code AS type_code, ut.name AS type_name,
                (SELECT COUNT(*) FROM device_keys k WHERE k.user_id = u.id) AS key_count,
                (SELECT COUNT(*) FROM relay_nodes r WHERE r.user_id = u.id) AS relay_count
         FROM users u LEFT JOIN user_types ut ON ut.id = u.user_type_id
         WHERE (? = '' OR u.nickname LIKE ? OR u.primary_email LIKE ?)
           AND (? = '' OR u.status = ?) AND (? IS NULL OR u.user_type_id = ?)
         ORDER BY u.created_at DESC LIMIT ? OFFSET ?",
    )
    .bind(&status_filter)
    .bind(&search)
    .bind(&search)
    .bind(&status_filter)
    .bind(&status_filter)
    .bind(type_id)
    .bind(type_id)
    .bind(per)
    .bind((page - 1) * per)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows
        .iter()
        .map(|r| json!({
            "id": r.get::<String, _>("id"),
            "email": r.get::<String, _>("primary_email"),
            "nickname": r.get::<String, _>("nickname"),
            "avatar_url": r.get::<String, _>("avatar_url"),
            "role": r.get::<String, _>("role"),
            "status": r.get::<String, _>("status"),
            "ban_reason": r.get::<Option<String>, _>("ban_reason"),
            "banned_until": r.get::<Option<String>, _>("banned_until"),
            "created_at": r.get::<String, _>("created_at"),
            "user_type_id": r.get::<i64, _>("user_type_id"),
            "user_type": {"code": r.get::<Option<String>, _>("type_code"), "name": r.get::<Option<String>, _>("type_name")},
            "key_count": r.get::<i64, _>("key_count"),
            "relay_count": r.get::<i64, _>("relay_count"),
        }))
        .collect();
    Ok(Json(json!({"users": items, "total": total, "page": page, "per_page": per})))
}

async fn user_detail(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let r = sqlx::query(
        "SELECT u.id, u.primary_email, u.nickname, u.bio, u.avatar_url, u.hide_on_leaderboard, u.role, u.status,
                u.ban_reason, u.banned_until, u.banned_by, u.banned_at, u.created_at, u.user_type_id,
                ut.code AS type_code, ut.name AS type_name
         FROM users u LEFT JOIN user_types ut ON ut.id = u.user_type_id WHERE u.id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .ok_or_else(|| ApiError::not_found("用户不存在"))?;
    let emails = sqlx::query("SELECT id, email, is_primary, verified_at, created_at FROM user_emails WHERE user_id = ? ORDER BY is_primary DESC")
        .bind(&id).fetch_all(&state.pool).await.unwrap_or_default();
    let oauth = sqlx::query("SELECT provider, provider_username, provider_avatar, bound_at FROM user_oauth_accounts WHERE user_id = ?")
        .bind(&id).fetch_all(&state.pool).await.unwrap_or_default();
    let keys = sqlx::query(
        "SELECT k.id, k.remark, k.key_prefix, k.key_last4, k.status, k.acl_mode, k.created_at,
                d.hostname, d.is_online, d.last_seen_at, d.device_type
         FROM device_keys k LEFT JOIN devices d ON d.key_id = k.id WHERE k.user_id = ? ORDER BY k.created_at DESC",
    )
    .bind(&id).fetch_all(&state.pool).await.unwrap_or_default();
    let relays = sqlx::query(
        "SELECT id, node_name, is_official, region_country, region_city, status, bandwidth_limit_mbps, measured_mbps, congestion_level, total_bytes_forwarded
         FROM relay_nodes WHERE user_id = ? ORDER BY created_at DESC",
    )
    .bind(&id).fetch_all(&state.pool).await.unwrap_or_default();
    let events = sqlx::query(
        "SELECT action, ip, detail_json, created_at FROM audit_logs WHERE actor_user_id = ? OR (target_type = 'user' AND target_id = ?)
         ORDER BY created_at DESC LIMIT 30",
    )
    .bind(&id).bind(&id).fetch_all(&state.pool).await.unwrap_or_default();
    Ok(Json(json!({
        "user": {
            "id": r.get::<String, _>("id"),
            "email": r.get::<String, _>("primary_email"),
            "nickname": r.get::<String, _>("nickname"),
            "bio": r.get::<String, _>("bio"),
            "avatar_url": r.get::<String, _>("avatar_url"),
            "hide_on_leaderboard": r.get::<i64, _>("hide_on_leaderboard") != 0,
            "role": r.get::<String, _>("role"),
            "status": r.get::<String, _>("status"),
            "ban_reason": r.get::<Option<String>, _>("ban_reason"),
            "banned_until": r.get::<Option<String>, _>("banned_until"),
            "banned_at": r.get::<Option<String>, _>("banned_at"),
            "created_at": r.get::<String, _>("created_at"),
            "user_type_id": r.get::<i64, _>("user_type_id"),
            "user_type": {"code": r.get::<Option<String>, _>("type_code"), "name": r.get::<Option<String>, _>("type_name")},
        },
        "emails": emails.iter().map(|e| json!({
            "id": e.get::<String, _>("id"), "email": e.get::<String, _>("email"),
            "is_primary": e.get::<i64, _>("is_primary") != 0,
            "verified": e.get::<Option<String>, _>("verified_at").is_some(),
            "created_at": e.get::<String, _>("created_at"),
        })).collect::<Vec<_>>(),
        "oauth": oauth.iter().map(|o| json!({
            "provider": o.get::<String, _>("provider"),
            "provider_username": o.get::<Option<String>, _>("provider_username"),
            "provider_avatar": o.get::<Option<String>, _>("provider_avatar"),
            "bound_at": o.get::<String, _>("bound_at"),
        })).collect::<Vec<_>>(),
        "keys": keys.iter().map(|k| json!({
            "id": k.get::<String, _>("id"), "remark": k.get::<String, _>("remark"),
            "key_display": format!("{}••••{}", k.get::<String, _>("key_prefix"), k.get::<String, _>("key_last4")),
            "status": k.get::<String, _>("status"), "acl_mode": k.get::<String, _>("acl_mode"),
            "created_at": k.get::<String, _>("created_at"),
            "hostname": k.get::<Option<String>, _>("hostname"),
            "is_online": k.get::<Option<i64>, _>("is_online").unwrap_or(0) != 0,
            "last_seen_at": k.get::<Option<String>, _>("last_seen_at"),
            "device_type": k.get::<Option<String>, _>("device_type"),
        })).collect::<Vec<_>>(),
        "relays": relays.iter().map(|x| json!({
            "id": x.get::<String, _>("id"), "node_name": x.get::<String, _>("node_name"),
            "is_official": x.get::<i64, _>("is_official") != 0,
            "region_country": x.get::<String, _>("region_country"), "region_city": x.get::<String, _>("region_city"),
            "status": x.get::<String, _>("status"),
            "bandwidth_limit_mbps": x.get::<f64, _>("bandwidth_limit_mbps"),
            "measured_mbps": x.get::<f64, _>("measured_mbps"),
            "congestion_level": x.get::<i64, _>("congestion_level"),
            "total_bytes_forwarded": x.get::<i64, _>("total_bytes_forwarded"),
        })).collect::<Vec<_>>(),
        "events": events.iter().map(|e| json!({
            "action": e.get::<String, _>("action"),
            "ip": e.get::<Option<String>, _>("ip"),
            "detail": serde_json::from_str::<Value>(&e.get::<String, _>("detail_json")).unwrap_or(Value::Null),
            "created_at": e.get::<String, _>("created_at"),
        })).collect::<Vec<_>>(),
    })))
}

async fn kick_user_sessions_and_devices(state: &AppState, user_id: &str) {
    // Mark sessions revoked (kept as tombstones so banned users still receive 403 ACCOUNT_BANNED with admin email,
    // while kicked active users receive 401 and must sign in again).
    let _ = sqlx::query("UPDATE sessions SET revoked = 1 WHERE user_id = ?")
        .bind(user_id)
        .execute(&state.pool)
        .await;
    let device_ids: Vec<String> = sqlx::query_scalar("SELECT d.id FROM devices d JOIN device_keys k ON k.id = d.key_id WHERE k.user_id = ?")
        .bind(user_id)
        .fetch_all(&state.pool)
        .await
        .unwrap_or_default();
    for did in &device_ids {
        if let Some(conn) = state.hub.devices.lock().await.remove(did) {
            let _ = conn.send_json(&json!({"type": "kicked", "reason": "account_restricted", "message": "账号已被管理员限制，连接已断开"})).await;
        }
    }
    let _ = sqlx::query("UPDATE devices SET is_online = 0, current_route = 'none' WHERE key_id IN (SELECT id FROM device_keys WHERE user_id = ?)")
        .bind(user_id)
        .execute(&state.pool)
        .await;
    let _ = sqlx::query("UPDATE relay_nodes SET status = 'offline', last_offline_at = ? WHERE user_id = ?")
        .bind(now())
        .bind(user_id)
        .execute(&state.pool)
        .await;
    let mut bridges = state.hub.pty_sessions.lock().await;
    bridges.retain(|_, b| {
        if b.user_id == user_id {
            let _ = b.tx_browser.send(json!({"type": "exit", "reason": "account_restricted"}).to_string());
            false
        } else {
            true
        }
    });
}

#[derive(Deserialize)]
pub struct BanBody {
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub banned_until: Option<String>,
}

async fn ban_user(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
    Json(body): Json<BanBody>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let target = sqlx::query("SELECT role FROM users WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("用户不存在"))?;
    let target_role: String = target.get("role");
    if target_role == "superadmin" {
        return Err(ApiError::forbidden("FORBIDDEN", "不能封禁超级管理员"));
    }
    if target_role == "admin" && user.role != "superadmin" {
        return Err(ApiError::forbidden("FORBIDDEN", "只有超级管理员可以封禁管理员"));
    }
    if id == user.user_id {
        return Err(ApiError::bad_request("SELF_BAN", "不能封禁自己"));
    }
    let until = body.banned_until.clone().filter(|s| !s.trim().is_empty());
    if let Some(u) = &until {
        if chrono::DateTime::parse_from_rfc3339(u).is_err() && u.as_str() <= now().as_str() {
            return Err(ApiError::bad_request("INVALID_BANNED_UNTIL", "封禁截止时间格式无效或已过期"));
        }
    }
    let reason = sanitize_text(&body.reason, 200);
    sqlx::query("UPDATE users SET status = 'banned', ban_reason = ?, banned_until = ?, banned_by = ?, banned_at = ? WHERE id = ?")
        .bind(if reason.is_empty() { None } else { Some(reason.clone()) })
        .bind(&until)
        .bind(&user.user_id)
        .bind(now())
        .bind(&id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    kick_user_sessions_and_devices(&state, &id).await;
    audit(&state.pool, Some(&user.user_id), "admin.user_ban", Some("user"), Some(&id), &ip, json!({"reason": reason, "banned_until": until})).await;
    Ok(Json(json!({"ok": true, "admin_email": crate::util::admin_contact_email(&state.pool).await})))
}

async fn unban_user(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE id = ?")
        .bind(&id).fetch_optional(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    if exists.is_none() {
        return Err(ApiError::not_found("用户不存在"));
    }
    sqlx::query("UPDATE users SET status = 'active', ban_reason = NULL, banned_until = NULL, banned_by = NULL, banned_at = NULL WHERE id = ?")
        .bind(&id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "admin.user_unban", Some("user"), Some(&id), &ip, json!({})).await;
    Ok(Json(json!({"ok": true})))
}

async fn kick_user(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM users WHERE id = ?")
        .bind(&id).fetch_optional(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    if exists.is_none() {
        return Err(ApiError::not_found("用户不存在"));
    }
    kick_user_sessions_and_devices(&state, &id).await;
    audit(&state.pool, Some(&user.user_id), "admin.user_kick", Some("user"), Some(&id), &ip, json!({})).await;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct UserTypeAssignBody {
    pub user_type_id: i64,
}

async fn set_user_type(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
    Json(body): Json<UserTypeAssignBody>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let ut: Option<(i64,)> = sqlx::query_as("SELECT id FROM user_types WHERE id = ?")
        .bind(body.user_type_id).fetch_optional(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    if ut.is_none() {
        return Err(ApiError::bad_request("INVALID_USER_TYPE", "用户类型不存在"));
    }
    sqlx::query("UPDATE users SET user_type_id = ? WHERE id = ?")
        .bind(body.user_type_id)
        .bind(&id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "admin.user_type_changed", Some("user"), Some(&id), &ip, json!({"user_type_id": body.user_type_id})).await;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct RoleBody {
    pub role: String,
}

async fn set_user_role(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
    Json(body): Json<RoleBody>,
) -> ApiResult<Json<Value>> {
    require_superadmin(&user)?;
    let ip = client_ip(&headers);
    if !["user", "admin", "superadmin"].contains(&body.role.as_str()) {
        return Err(ApiError::bad_request("INVALID_ROLE", "角色仅支持 user / admin / superadmin"));
    }
    let target = sqlx::query("SELECT role FROM users WHERE id = ?")
        .bind(&id).fetch_optional(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("用户不存在"))?;
    let old_role: String = target.get("role");
    if old_role == "superadmin" && body.role != "superadmin" {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'superadmin'")
            .fetch_one(&state.pool).await.unwrap_or(0);
        if count <= 1 {
            return Err(ApiError::bad_request("LAST_SUPERADMIN", "不能撤销最后一个超级管理员"));
        }
    }
    sqlx::query("UPDATE users SET role = ? WHERE id = ?")
        .bind(&body.role)
        .bind(&id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "admin.role_changed", Some("user"), Some(&id), &ip, json!({"from": old_role, "to": body.role})).await;
    Ok(Json(json!({"ok": true})))
}

async fn admin_unbind_key(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let device: Option<(String,)> = sqlx::query_as("SELECT id FROM devices WHERE key_id = ?")
        .bind(&id).fetch_optional(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    if let Some((did,)) = &device {
        if let Some(conn) = state.hub.devices.lock().await.remove(did) {
            let _ = conn.send_json(&json!({"type": "kicked", "reason": "admin_unbind"})).await;
        }
        sqlx::query("UPDATE relay_nodes SET status = 'offline', device_id = NULL WHERE device_id = ?")
            .bind(did).execute(&state.pool).await.ok();
        sqlx::query("DELETE FROM devices WHERE id = ?").bind(did).execute(&state.pool).await.ok();
    }
    let res = sqlx::query("UPDATE device_keys SET status = 'unbound' WHERE id = ?")
        .bind(&id).execute(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("Key 不存在"));
    }
    audit(&state.pool, Some(&user.user_id), "admin.key_unbind", Some("key"), Some(&id), &ip, json!({})).await;
    Ok(Json(json!({"ok": true})))
}

// ---------------------------------------------------------------------------
// User types
// ---------------------------------------------------------------------------

async fn list_user_types(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let rows = sqlx::query(
        "SELECT t.id, t.code, t.name, t.api_rpm, t.max_exec_timeout_sec, t.allow_relay, t.is_admin_unlimited, t.created_at,
                (SELECT COUNT(*) FROM users u WHERE u.user_type_id = t.id) AS user_count
         FROM user_types t ORDER BY t.id ASC",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows.iter().map(|r| json!({
        "id": r.get::<i64, _>("id"), "code": r.get::<String, _>("code"), "name": r.get::<String, _>("name"),
        "api_rpm": r.get::<i64, _>("api_rpm"), "max_exec_timeout_sec": r.get::<i64, _>("max_exec_timeout_sec"),
        "allow_relay": r.get::<i64, _>("allow_relay") != 0,
        "is_admin_unlimited": r.get::<i64, _>("is_admin_unlimited") != 0,
        "created_at": r.get::<String, _>("created_at"), "user_count": r.get::<i64, _>("user_count"),
    })).collect();
    Ok(Json(json!({"user_types": items})))
}

#[derive(Deserialize)]
pub struct UserTypeBody {
    #[serde(default)]
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub api_rpm: i64,
    #[serde(default = "default_timeout")]
    pub max_exec_timeout_sec: i64,
    #[serde(default = "default_true")]
    pub allow_relay: bool,
    #[serde(default)]
    pub is_admin_unlimited: bool,
}

fn default_timeout() -> i64 {
    300
}
fn default_true() -> bool {
    true
}

async fn create_user_type(
    State(state): State<AppState>,
    user: AuthUser,
    headers: axum::http::HeaderMap,
    Json(body): Json<UserTypeBody>,
) -> ApiResult<Json<Value>> {
    require_superadmin(&user)?;
    let ip = client_ip(&headers);
    let code = sanitize_text(&body.code, 32).to_ascii_lowercase().replace(' ', "_");
    let name = sanitize_text(&body.name, 32);
    if code.len() < 2 || name.chars().count() < 2 {
        return Err(ApiError::bad_request("INVALID_INPUT", "类型标识与名称至少 2 个字符"));
    }
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM user_types WHERE code = ?")
        .bind(&code).fetch_optional(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    if exists.is_some() {
        return Err(ApiError::conflict("TYPE_EXISTS", "该类型标识已存在"));
    }
    sqlx::query("INSERT INTO user_types (code, name, api_rpm, max_exec_timeout_sec, allow_relay, is_admin_unlimited, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(&code).bind(&name).bind(body.api_rpm.max(0)).bind(body.max_exec_timeout_sec.clamp(1, 86400))
        .bind(if body.allow_relay { 1 } else { 0 }).bind(if body.is_admin_unlimited { 1 } else { 0 }).bind(now())
        .execute(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "admin.user_type_created", Some("user_type"), Some(&code), &ip, json!({"name": name})).await;
    Ok(Json(json!({"ok": true})))
}

async fn update_user_type(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
    Json(body): Json<UserTypeBody>,
) -> ApiResult<Json<Value>> {
    require_superadmin(&user)?;
    let ip = client_ip(&headers);
    let target_id: i64 = id.parse().map_err(|_| ApiError::bad_request("INVALID_ID", "无效的类型 ID"))?;
    let existing = sqlx::query("SELECT code FROM user_types WHERE id = ?")
        .bind(target_id).fetch_optional(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("用户类型不存在"))?;
    let code_old: String = existing.get("code");
    if code_old == "free" || code_old == "admin" {
        // protect key policy flags of core types
        sqlx::query("UPDATE user_types SET name = ?, api_rpm = ?, max_exec_timeout_sec = ?, allow_relay = ? WHERE id = ?")
            .bind(sanitize_text(&body.name, 32))
            .bind(body.api_rpm.max(0))
            .bind(body.max_exec_timeout_sec.clamp(1, 86400))
            .bind(if body.allow_relay { 1 } else { 0 })
            .bind(target_id)
            .execute(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    } else {
        sqlx::query("UPDATE user_types SET name = ?, api_rpm = ?, max_exec_timeout_sec = ?, allow_relay = ?, is_admin_unlimited = ? WHERE id = ?")
            .bind(sanitize_text(&body.name, 32))
            .bind(body.api_rpm.max(0))
            .bind(body.max_exec_timeout_sec.clamp(1, 86400))
            .bind(if body.allow_relay { 1 } else { 0 })
            .bind(if body.is_admin_unlimited { 1 } else { 0 })
            .bind(target_id)
            .execute(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    }
    audit(&state.pool, Some(&user.user_id), "admin.user_type_updated", Some("user_type"), Some(&code_old), &ip, json!({"name": body.name})).await;
    Ok(Json(json!({"ok": true})))
}

async fn delete_user_type(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Value>> {
    require_superadmin(&user)?;
    let ip = client_ip(&headers);
    let target_id: i64 = id.parse().map_err(|_| ApiError::bad_request("INVALID_ID", "无效的类型 ID"))?;
    let row = sqlx::query("SELECT code FROM user_types WHERE id = ?")
        .bind(target_id).fetch_optional(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("用户类型不存在"))?;
    let code: String = row.get("code");
    if code == "free" || code == "admin" {
        return Err(ApiError::bad_request("PROTECTED_TYPE", "内置基础用户类型不可删除"));
    }
    let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE user_type_id = ?")
        .bind(target_id).fetch_one(&state.pool).await.unwrap_or(0);
    if used > 0 {
        return Err(ApiError::conflict("TYPE_IN_USE", format!("仍有 {} 个用户使用该类型，无法删除", used)));
    }
    sqlx::query("DELETE FROM user_types WHERE id = ?").bind(target_id).execute(&state.pool).await.ok();
    audit(&state.pool, Some(&user.user_id), "admin.user_type_deleted", Some("user_type"), Some(&code), &ip, json!({})).await;
    Ok(Json(json!({"ok": true})))
}

// ---------------------------------------------------------------------------
// Site settings
// ---------------------------------------------------------------------------

fn mask_secret(s: &str) -> String {
    if s.is_empty() {
        "".to_string()
    } else {
        "••••••••".to_string()
    }
}

pub fn sanitize_page_value(v: &Value) -> Value {
    match v {
        Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), sanitize_page_value(v))).collect()),
        Value::Array(arr) => Value::Array(arr.iter().map(sanitize_page_value).collect()),
        Value::String(s) => {
            if s.contains("<script") || s.contains("javascript:") || s.contains("onerror=") || s.contains("onload=") {
                Value::String(s.replace('<', "&lt;").replace('>', "&gt;"))
            } else {
                Value::String(s.clone())
            }
        }
        other => other.clone(),
    }
}

async fn get_settings(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let rows = sqlx::query("SELECT key, value_json, is_encrypted, is_public, updated_at FROM site_settings ORDER BY key")
        .fetch_all(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let mut out = Map::new();
    for r in rows {
        let key: String = r.get("key");
        let mut val: Value = serde_json::from_str(&r.get::<String, _>("value_json")).unwrap_or(Value::Null);
        if key == "oauth_github" || key == "oauth_linuxdo" {
            if let Some(obj) = val.as_object_mut() {
                let sec = obj.get("client_secret").and_then(|v| v.as_str()).unwrap_or("");
                let decrypted = if sec.starts_with("enc:v1:") { crate::util::decrypt_secret(sec) } else { sec.to_string() };
                obj.insert("client_secret".into(), json!(mask_secret(&decrypted)));
                obj.insert("has_secret".into(), json!(!decrypted.is_empty()));
            }
        }
        out.insert(
            key,
            json!({
                "value": val,
                "is_public": r.get::<i64, _>("is_public") != 0,
                "updated_at": r.get::<String, _>("updated_at"),
            }),
        );
    }
    Ok(Json(json!({"settings": Value::Object(out), "admin_contact_email": crate::util::admin_contact_email(&state.pool).await})))
}

fn validate_url_or_empty(u: &str) -> bool {
    u.is_empty() || u.starts_with("http://") || u.starts_with("https://")
}

fn merge_secret(existing: &str, incoming: &str) -> String {
    if incoming.contains('•') || incoming == "********" || incoming.is_empty() && existing.starts_with("enc:v1:") {
        existing.to_string()
    } else if incoming.is_empty() {
        String::new()
    } else {
        crate::util::encrypt_secret(incoming)
    }
}

async fn put_settings(
    State(state): State<AppState>,
    user: AuthUser,
    headers: axum::http::HeaderMap,
    Json(body): Json<Map<String, Value>>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let sensitive = ["oauth_github", "oauth_linuxdo"];
    let public_keys = ["site_name", "site_tagline", "admin_contact_email", "seo_title", "seo_description", "seo_keywords", "brand_logo_url", "favicon_url", "register_enabled", "register_daily_limit", "captcha_enabled", "email_whitelist", "download_links"];
    for (key, value) in body.iter() {
        if sensitive.contains(&key.as_str()) {
            require_superadmin(&user)?;
        }
        if !public_keys.contains(&key.as_str()) && !sensitive.contains(&key.as_str()) {
            return Err(ApiError::bad_request("UNKNOWN_SETTING", format!("未知配置项: {}", key)));
        }
        match key.as_str() {
            "admin_contact_email" => {
                let email = value.as_str().unwrap_or("");
                if !is_valid_email(email) {
                    return Err(ApiError::bad_request("INVALID_EMAIL", "管理员联系邮箱格式无效"));
                }
                set_setting(&state.pool, key, value, false, true, Some(&user.user_id)).await.map_err(|e| ApiError::internal(e.to_string()))?;
            }
            "register_enabled" | "captcha_enabled" => {
                if !value.is_boolean() {
                    return Err(ApiError::bad_request("INVALID_VALUE", format!("{} 必须为布尔值", key)));
                }
                set_setting(&state.pool, key, value, false, true, Some(&user.user_id)).await.map_err(|e| ApiError::internal(e.to_string()))?;
            }
            "register_daily_limit" => {
                let limit = value.as_u64().filter(|n| *n <= 1_000_000).ok_or_else(|| {
                    ApiError::bad_request("INVALID_VALUE", "每日注册人数上限必须为 0 至 1000000 的整数")
                })?;
                set_setting(&state.pool, key, &json!(limit), false, true, Some(&user.user_id)).await.map_err(|e| ApiError::internal(e.to_string()))?;
            }
            "email_whitelist" => {
                let arr = value.as_array().ok_or_else(|| ApiError::bad_request("INVALID_VALUE", "email_whitelist 必须为数组"))?;
                let domains: Vec<String> = arr
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(|s| s.trim().trim_start_matches('@').to_ascii_lowercase())
                    .filter(|s| !s.is_empty() && s.contains('.'))
                    .collect();
                if domains.is_empty() {
                    return Err(ApiError::bad_request("INVALID_VALUE", "邮箱白名单至少包含一个有效域名"));
                }
                set_setting(&state.pool, key, &json!(domains), false, true, Some(&user.user_id)).await.map_err(|e| ApiError::internal(e.to_string()))?;
            }
            "download_links" => {
                if !value.is_object() {
                    return Err(ApiError::bad_request("INVALID_VALUE", "download_links 必须为对象"));
                }
                set_setting(&state.pool, key, value, false, true, Some(&user.user_id)).await.map_err(|e| ApiError::internal(e.to_string()))?;
            }
            "brand_logo_url" | "favicon_url" => {
                let s = value.as_str().unwrap_or("");
                if !validate_url_or_empty(s) && !s.starts_with('/') {
                    return Err(ApiError::bad_request("INVALID_URL", "URL 必须以 http(s):// 或 / 开头"));
                }
                set_setting(&state.pool, key, value, false, true, Some(&user.user_id)).await.map_err(|e| ApiError::internal(e.to_string()))?;
            }
            "oauth_github" | "oauth_linuxdo" => {
                let existing = get_setting_value(&state.pool, key).await.unwrap_or(json!({}));
                let mut merged = existing.as_object().cloned().unwrap_or_default();
                let incoming = value.as_object().ok_or_else(|| ApiError::bad_request("INVALID_VALUE", "OAuth 配置必须为对象"))?;
                for (k, v) in incoming {
                    match k.as_str() {
                        "client_secret" => {
                            let old = existing.get("client_secret").and_then(|x| x.as_str()).unwrap_or("");
                            let new_sec = merge_secret(old, v.as_str().unwrap_or(""));
                            merged.insert("client_secret".into(), json!(new_sec));
                        }
                        "enabled" => { merged.insert("enabled".into(), json!(v.as_bool().unwrap_or(false))); }
                        "authorize_url" | "token_url" | "userinfo_url" | "redirect_uri" => {
                            let s = v.as_str().unwrap_or("");
                            if !validate_url_or_empty(s) {
                                return Err(ApiError::bad_request("INVALID_URL", "OAuth 地址必须以 http(s):// 开头"));
                            }
                            merged.insert(k.clone(), json!(s));
                        }
                        "client_id" | "scope" => { merged.insert(k.clone(), json!(sanitize_text(v.as_str().unwrap_or(""), 256))); }
                        _ => {}
                    }
                }
                set_setting(&state.pool, key, &Value::Object(merged), false, false, Some(&user.user_id)).await.map_err(|e| ApiError::internal(e.to_string()))?;
            }
            _ => {
                let s = value.as_str().map(|s| sanitize_text(s, 300)).unwrap_or_default();
                set_setting(&state.pool, key, &json!(s), false, true, Some(&user.user_id)).await.map_err(|e| ApiError::internal(e.to_string()))?;
            }
        }
    }
    let keys: Vec<String> = body.keys().cloned().collect();
    audit(&state.pool, Some(&user.user_id), "admin.settings_updated", Some("settings"), Some("site_settings"), &ip, json!({"keys": keys})).await;
    Ok(Json(json!({"ok": true, "config_version": now()})))
}

// ---------------------------------------------------------------------------
// Registration requests (申请制注册审批)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct RegistrationListQuery {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub per_page: Option<String>,
}

async fn list_registrations(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<RegistrationListQuery>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let (page, per) = parse_page(json!({
        "page": query.page.clone().unwrap_or_default(),
        "per_page": query.per_page.clone().unwrap_or_default(),
    }));
    let status = query.status.trim().to_ascii_lowercase();
    let status = if matches!(status.as_str(), "pending" | "approved" | "rejected") {
        status
    } else {
        String::new()
    };
    let q = query.q.trim().to_string();
    let like = format!("%{}%", q);
    let mut where_sql = String::from(" WHERE 1=1");
    if !status.is_empty() {
        where_sql.push_str(" AND r.status = ?");
    }
    if !q.is_empty() {
        where_sql.push_str(" AND (r.email LIKE ? OR r.nickname LIKE ?)");
    }
    let total: i64 = {
        let count_sql = format!("SELECT COUNT(*) FROM registration_requests r{}", where_sql);
        let mut stmt = sqlx::query_scalar::<_, i64>(&count_sql);
        if !status.is_empty() {
            stmt = stmt.bind(&status);
        }
        if !q.is_empty() {
            stmt = stmt.bind(&like).bind(&like);
        }
        stmt.fetch_one(&state.pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
    };
    let list_sql = format!(
        "SELECT r.id, r.email, r.nickname, r.reason, r.status, r.review_note, r.created_at, r.reviewed_at,
                u.nickname AS reviewer
         FROM registration_requests r LEFT JOIN users u ON u.id = r.reviewed_by
         {where_sql} ORDER BY r.created_at DESC LIMIT ? OFFSET ?",
        where_sql = where_sql
    );
    let mut stmt = sqlx::query(&list_sql);
    if !status.is_empty() {
        stmt = stmt.bind(&status);
    }
    if !q.is_empty() {
        stmt = stmt.bind(&like).bind(&like);
    }
    let rows = stmt
        .bind(per)
        .bind((page - 1) * per)
        .fetch_all(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.get::<String, _>("id"),
                "email": r.get::<String, _>("email"),
                "nickname": r.get::<String, _>("nickname"),
                "reason": r.get::<Option<String>, _>("reason"),
                "status": r.get::<String, _>("status"),
                "review_note": r.get::<Option<String>, _>("review_note"),
                "reviewer": r.get::<Option<String>, _>("reviewer"),
                "reviewed_at": r.get::<Option<String>, _>("reviewed_at"),
                "created_at": r.get::<String, _>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!({"requests": items, "total": total, "page": page, "per_page": per})))
}

#[derive(Deserialize, Default)]
pub struct ApproveRegistrationBody {
    #[serde(default)]
    pub user_type_id: Option<i64>,
}

async fn approve_registration(
    State(state): State<AppState>,
    user: AuthUser,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<ApproveRegistrationBody>>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let row = sqlx::query(
        "SELECT id, email, nickname, password_hash, status FROM registration_requests WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .ok_or_else(|| ApiError::not_found("注册申请不存在"))?;
    let status: String = row.get("status");
    if status != "pending" {
        return Err(ApiError::conflict("REQUEST_REVIEWED", "该注册申请已处理"));
    }
    let email: String = row.get("email");
    let nickname: String = row.get("nickname");
    let password_hash: String = row.get("password_hash");
    let taken: Option<(String,)> = sqlx::query_as("SELECT id FROM user_emails WHERE email = ?")
        .bind(&email)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if taken.is_some() {
        return Err(ApiError::conflict("EMAIL_TAKEN", "该邮箱已被其他账号占用，请驳回该申请"));
    }
    let type_id = match body.and_then(|b| b.0.user_type_id) {
        Some(v) => v,
        None => sqlx::query_scalar("SELECT id FROM user_types WHERE code = 'free'")
            .fetch_optional(&state.pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .unwrap_or(1),
    };
    // 每日注册配额在审批环节生效：批准即等于当天新增一个账号。
    crate::auth::check_daily_registration_limit(&state.pool).await?;
    let user_id = new_id("usr");
    let ts = now();
    let mut tx = state.pool.begin().await.map_err(|e| ApiError::internal(e.to_string()))?;
    sqlx::query(
        "INSERT INTO users (id, primary_email, password_hash, nickname, bio, role, user_type_id, status, created_at)
         VALUES (?, ?, ?, ?, '', 'user', ?, 'active', ?)",
    )
    .bind(&user_id)
    .bind(&email)
    .bind(&password_hash)
    .bind(&nickname)
    .bind(type_id)
    .bind(&ts)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    sqlx::query(
        "INSERT INTO user_emails (id, user_id, email, is_primary, verified_at, created_at) VALUES (?, ?, ?, 1, ?, ?)",
    )
    .bind(new_id("em"))
    .bind(&user_id)
    .bind(&email)
    .bind(&ts)
    .bind(&ts)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    sqlx::query(
        "UPDATE registration_requests SET status = 'approved', reviewed_by = ?, reviewed_at = ? WHERE id = ?",
    )
    .bind(&user.user_id)
    .bind(&ts)
    .bind(&id)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    tx.commit().await.map_err(|e| ApiError::internal(e.to_string()))?;
    audit(
        &state.pool,
        Some(&user.user_id),
        "admin.registration_approved",
        Some("user"),
        Some(&user_id),
        &ip,
        json!({"request_id": id, "email": email}),
    )
    .await;
    Ok(Json(json!({"ok": true, "user_id": user_id, "message": "已通过该注册申请"})))
}

#[derive(Deserialize)]
pub struct RejectRegistrationBody {
    #[serde(default)]
    pub note: String,
}

async fn reject_registration(
    State(state): State<AppState>,
    user: AuthUser,
    headers: axum::http::HeaderMap,
    Path(id): Path<String>,
    body: Option<Json<RejectRegistrationBody>>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let note = body
        .map(|b| sanitize_text(&b.0.note, 200))
        .unwrap_or_default();
    let row = sqlx::query("SELECT email, status FROM registration_requests WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("注册申请不存在"))?;
    if row.get::<String, _>("status") != "pending" {
        return Err(ApiError::conflict("REQUEST_REVIEWED", "该注册申请已处理"));
    }
    let email: String = row.get("email");
    sqlx::query(
        "UPDATE registration_requests SET status = 'rejected', review_note = ?, reviewed_by = ?, reviewed_at = ? WHERE id = ?",
    )
    .bind(&note)
    .bind(&user.user_id)
    .bind(now())
    .bind(&id)
    .execute(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(
        &state.pool,
        Some(&user.user_id),
        "admin.registration_rejected",
        Some("registration_request"),
        Some(&id),
        &ip,
        json!({"email": email, "note": note}),
    )
    .await;
    Ok(Json(json!({"ok": true, "message": "已驳回该注册申请"})))
}

// ---------------------------------------------------------------------------
// Page CMS
// ---------------------------------------------------------------------------

async fn load_page_sections(
    pool: &sqlx::SqlitePool,
    slug: &str,
) -> (Map<String, Value>, Option<String>) {
    let rows = sqlx::query("SELECT section_key, content_json, updated_at FROM page_configs WHERE page_slug = ?")
        .bind(slug)
        .fetch_all(pool)
        .await
        .unwrap_or_default();
    let mut sections = Map::new();
    let mut updated_at: Option<String> = None;
    for r in rows {
        let key: String = r.get("section_key");
        let content: Value = serde_json::from_str(&r.get::<String, _>("content_json")).unwrap_or(Value::Null);
        let ts: String = r.get("updated_at");
        if updated_at.as_ref().map(|x| &ts > x).unwrap_or(true) {
            updated_at = Some(ts);
        }
        sections.insert(key, content);
    }
    (sections, updated_at)
}

async fn list_pages(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let slugs: Vec<String> = sqlx::query_scalar("SELECT DISTINCT page_slug FROM page_configs ORDER BY page_slug")
        .fetch_all(&state.pool)
        .await
        .unwrap_or_default();
    let mut pages = Map::new();
    let mut all_slugs = slugs.clone();
    for extra in ["home", "download", "relay", "about", "auth", "legal"] {
        if !all_slugs.iter().any(|s| s == extra) {
            all_slugs.push(extra.to_string());
        }
    }
    for slug in all_slugs.iter() {
        if pages.contains_key(slug.as_str()) {
            continue;
        }
        let (sections, updated_at) = load_page_sections(&state.pool, slug).await;
        pages.insert(
            slug.clone(),
            json!({
                "slug": slug,
                "sections": Value::Object(sections),
                "updated_at": updated_at,
            }),
        );
    }
    Ok(Json(json!({"pages": Value::Object(pages)})))
}

#[derive(Deserialize)]
pub struct PageSaveBody {
    pub sections: Map<String, Value>,
}

fn validate_slug(slug: &str) -> ApiResult<String> {
    let s = slug.trim().to_ascii_lowercase();
    if s.is_empty() || s.len() > 32 || !s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(ApiError::bad_request("INVALID_SLUG", "页面标识仅允许字母、数字、下划线与短横线"));
    }
    Ok(s)
}

async fn save_page(
    State(state): State<AppState>,
    user: AuthUser,
    Path(slug): Path<String>,
    headers: axum::http::HeaderMap,
    Json(body): Json<PageSaveBody>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let slug = validate_slug(&slug)?;
    if body.sections.is_empty() {
        return Err(ApiError::bad_request("EMPTY_SECTIONS", "sections 不能为空"));
    }
    let ts = now();
    let mut tx = state.pool.begin().await.map_err(|e| ApiError::internal(e.to_string()))?;
    sqlx::query("DELETE FROM page_configs WHERE page_slug = ?")
        .bind(&slug)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    for (section_key, content) in body.sections.iter() {
        let sk = sanitize_text(section_key, 40);
        if sk.is_empty() {
            continue;
        }
        let safe = sanitize_page_value(content);
        sqlx::query("INSERT INTO page_configs (id, page_slug, section_key, content_json, updated_by, updated_at) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(new_id("pg"))
            .bind(&slug)
            .bind(&sk)
            .bind(safe.to_string())
            .bind(&user.user_id)
            .bind(&ts)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
    }
    tx.commit().await.map_err(|e| ApiError::internal(e.to_string()))?;
    audit(
        &state.pool,
        Some(&user.user_id),
        "admin.page_saved",
        Some("page"),
        Some(&slug),
        &ip,
        json!({"sections": body.sections.keys().cloned().collect::<Vec<_>>()}),
    )
    .await;
    Ok(Json(json!({"ok": true, "updated_at": ts})))
}

// ---------------------------------------------------------------------------
// Announcements
// ---------------------------------------------------------------------------

async fn list_admin_announcements(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let rows = sqlx::query(
        "SELECT a.*, (SELECT COUNT(*) FROM announcement_reads r WHERE r.announcement_id = a.id) AS read_count
         FROM announcements a ORDER BY a.is_pinned DESC, a.created_at DESC LIMIT 200",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows.iter().map(|r| json!({
        "id": r.get::<String, _>("id"),
        "title": r.get::<String, _>("title"),
        "content_md": r.get::<String, _>("content_md"),
        "category": r.get::<String, _>("category"),
        "level": r.get::<String, _>("level"),
        "placements": serde_json::from_str::<Value>(&r.get::<String, _>("placements_json")).unwrap_or(json!([])),
        "target_scope": r.get::<String, _>("target_scope"),
        "target_user_type_id": r.get::<Option<i64>, _>("target_user_type_id"),
        "is_pinned": r.get::<i64, _>("is_pinned") != 0,
        "publish_at": r.get::<Option<String>, _>("publish_at"),
        "expire_at": r.get::<Option<String>, _>("expire_at"),
        "status": r.get::<String, _>("status"),
        "created_by": r.get::<Option<String>, _>("created_by"),
        "created_at": r.get::<String, _>("created_at"),
        "read_count": r.get::<i64, _>("read_count"),
    })).collect();
    Ok(Json(json!({"announcements": items})))
}

#[derive(Deserialize)]
pub struct AnnouncementBody {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub content_md: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub level: String,
    #[serde(default)]
    pub placements: Vec<String>,
    #[serde(default)]
    pub target_scope: String,
    #[serde(default)]
    pub target_user_type_id: Option<i64>,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default)]
    pub publish_at: Option<String>,
    #[serde(default)]
    pub expire_at: Option<String>,
    #[serde(default)]
    pub status: String,
}

fn validate_announcement(body: &AnnouncementBody) -> ApiResult<(String, String, String, String, Vec<String>, String)> {
    let title = sanitize_text(&body.title, 120);
    if title.chars().count() < 2 {
        return Err(ApiError::bad_request("INVALID_TITLE", "公告标题至少 2 个字符"));
    }
    if body.content_md.trim().is_empty() {
        return Err(ApiError::bad_request("EMPTY_CONTENT", "公告正文不能为空"));
    }
    if body.content_md.len() > 100_000 {
        return Err(ApiError::bad_request("CONTENT_TOO_LONG", "公告正文过长"));
    }
    let content = sanitize_markdown(&body.content_md);
    let category = if ["system", "release", "maintenance", "relay", "security"].contains(&body.category.as_str()) {
        body.category.clone()
    } else {
        "system".to_string()
    };
    let level = if ["info", "important", "urgent"].contains(&body.level.as_str()) {
        body.level.clone()
    } else {
        "info".to_string()
    };
    let placements: Vec<String> = body
        .placements
        .iter()
        .filter(|p| ["banner", "console", "modal", "cli"].contains(&p.as_str()))
        .cloned()
        .collect();
    let placements = if placements.is_empty() { vec!["console".to_string()] } else { placements };
    let scope = if ["all", "authenticated", "user_type"].contains(&body.target_scope.as_str()) {
        body.target_scope.clone()
    } else {
        "all".to_string()
    };
    Ok((title, content, category, level, placements, scope))
}

async fn create_announcement(
    State(state): State<AppState>,
    user: AuthUser,
    headers: axum::http::HeaderMap,
    Json(body): Json<AnnouncementBody>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let (title, content, category, level, placements, scope) = validate_announcement(&body)?;
    let status = if body.status == "published" { "published" } else { "draft" };
    let id = new_id("ann");
    sqlx::query(
        "INSERT INTO announcements (id, title, content_md, category, level, placements_json, target_scope, target_user_type_id, is_pinned, publish_at, expire_at, status, created_by, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&title)
    .bind(&content)
    .bind(&category)
    .bind(&level)
    .bind(json!(placements).to_string())
    .bind(&scope)
    .bind(if scope == "user_type" { body.target_user_type_id } else { None })
    .bind(if body.is_pinned { 1 } else { 0 })
    .bind(body.publish_at.clone().filter(|s| !s.trim().is_empty()).or(Some(now())))
    .bind(body.expire_at.clone().filter(|s| !s.trim().is_empty()))
    .bind(status)
    .bind(&user.user_id)
    .bind(now())
    .execute(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "admin.announcement_created", Some("announcement"), Some(&id), &ip, json!({"title": title, "status": status})).await;
    Ok(Json(json!({"ok": true, "id": id})))
}

async fn update_announcement(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
    Json(body): Json<AnnouncementBody>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM announcements WHERE id = ?")
        .bind(&id).fetch_optional(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    if exists.is_none() {
        return Err(ApiError::not_found("公告不存在"));
    }
    let (title, content, category, level, placements, scope) = validate_announcement(&body)?;
    let status = if ["draft", "published", "revoked"].contains(&body.status.as_str()) { body.status.as_str() } else { "draft" };
    sqlx::query(
        "UPDATE announcements SET title = ?, content_md = ?, category = ?, level = ?, placements_json = ?, target_scope = ?,
           target_user_type_id = ?, is_pinned = ?, publish_at = ?, expire_at = ?, status = ? WHERE id = ?",
    )
    .bind(&title)
    .bind(&content)
    .bind(&category)
    .bind(&level)
    .bind(json!(placements).to_string())
    .bind(&scope)
    .bind(if scope == "user_type" { body.target_user_type_id } else { None })
    .bind(if body.is_pinned { 1 } else { 0 })
    .bind(body.publish_at.clone().filter(|s| !s.trim().is_empty()))
    .bind(body.expire_at.clone().filter(|s| !s.trim().is_empty()))
    .bind(status)
    .bind(&id)
    .execute(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "admin.announcement_updated", Some("announcement"), Some(&id), &ip, json!({"title": title})).await;
    Ok(Json(json!({"ok": true})))
}

async fn delete_announcement(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let res = sqlx::query("DELETE FROM announcements WHERE id = ?")
        .bind(&id).execute(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("公告不存在"));
    }
    sqlx::query("DELETE FROM announcement_reads WHERE announcement_id = ?").bind(&id).execute(&state.pool).await.ok();
    audit(&state.pool, Some(&user.user_id), "admin.announcement_deleted", Some("announcement"), Some(&id), &ip, json!({})).await;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct AnnouncementStatusBody {
    pub status: String,
}

async fn set_announcement_status(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
    Json(body): Json<AnnouncementStatusBody>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    if !["draft", "published", "revoked"].contains(&body.status.as_str()) {
        return Err(ApiError::bad_request("INVALID_STATUS", "无效的状态"));
    }
    let res = sqlx::query("UPDATE announcements SET status = ? WHERE id = ?")
        .bind(&body.status).bind(&id).execute(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("公告不存在"));
    }
    audit(&state.pool, Some(&user.user_id), "admin.announcement_status", Some("announcement"), Some(&id), &ip, json!({"status": body.status})).await;
    Ok(Json(json!({"ok": true})))
}

// ---------------------------------------------------------------------------
// Relay admin
// ---------------------------------------------------------------------------

async fn admin_list_relays(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let rows = sqlx::query(
        "SELECT r.*, u.nickname AS owner_nickname, u.primary_email AS owner_email, d.hostname, d.is_online
         FROM relay_nodes r LEFT JOIN users u ON u.id = r.user_id LEFT JOIN devices d ON d.id = r.device_id
         ORDER BY r.status = 'online' DESC, r.created_at DESC LIMIT 500",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows.iter().map(|r| json!({
        "id": r.get::<String, _>("id"),
        "node_name": r.get::<String, _>("node_name"),
        "is_official": r.get::<i64, _>("is_official") != 0,
        "user_id": r.get::<Option<String>, _>("user_id"),
        "owner_nickname": r.get::<Option<String>, _>("owner_nickname"),
        "owner_email": r.get::<Option<String>, _>("owner_email"),
        "region_country": r.get::<String, _>("region_country"),
        "region_city": r.get::<String, _>("region_city"),
        "geo_lat": r.get::<f64, _>("geo_lat"),
        "geo_lng": r.get::<f64, _>("geo_lng"),
        "bandwidth_limit_mbps": r.get::<f64, _>("bandwidth_limit_mbps"),
        "measured_mbps": r.get::<f64, _>("measured_mbps"),
        "congestion_level": r.get::<i64, _>("congestion_level"),
        "region_scarcity_factor": r.get::<f64, _>("region_scarcity_factor"),
        "stability_factor": r.get::<f64, _>("stability_factor"),
        "stable_online_seconds": r.get::<i64, _>("stable_online_seconds"),
        "total_bytes_forwarded": r.get::<i64, _>("total_bytes_forwarded"),
        "status": r.get::<String, _>("status"),
        "hostname": r.get::<Option<String>, _>("hostname"),
        "device_online": r.get::<Option<i64>, _>("is_online").unwrap_or(0) != 0,
        "created_at": r.get::<String, _>("created_at"),
        "last_heartbeat_at": r.get::<Option<String>, _>("last_heartbeat_at"),
    })).collect();
    Ok(Json(json!({"relays": items})))
}

async fn admin_disable_relay(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let res = sqlx::query("UPDATE relay_nodes SET status = 'disabled', measured_mbps = 0, congestion_level = 0, last_offline_at = ? WHERE id = ?")
        .bind(now()).bind(&id).execute(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("中继节点不存在"));
    }
    audit(&state.pool, Some(&user.user_id), "admin.relay_disabled", Some("relay"), Some(&id), &ip, json!({})).await;
    Ok(Json(json!({"ok": true})))
}

async fn admin_enable_relay(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let row = sqlx::query("SELECT r.device_id, d.is_online FROM relay_nodes r LEFT JOIN devices d ON d.id = r.device_id WHERE r.id = ?")
        .bind(&id).fetch_optional(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("中继节点不存在"))?;
    let device_online = row.get::<Option<i64>, _>("is_online").unwrap_or(0) != 0;
    let new_status = if device_online { "online" } else { "offline" };
    sqlx::query("UPDATE relay_nodes SET status = ? WHERE id = ?")
        .bind(new_status).bind(&id).execute(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "admin.relay_enabled", Some("relay"), Some(&id), &ip, json!({})).await;
    Ok(Json(json!({"ok": true, "status": new_status})))
}

async fn admin_delete_relay(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let ip = client_ip(&headers);
    let res = sqlx::query("DELETE FROM relay_nodes WHERE id = ?")
        .bind(&id).execute(&state.pool).await.map_err(|e| ApiError::internal(e.to_string()))?;
    if res.rows_affected() == 0 {
        return Err(ApiError::not_found("中继节点不存在"));
    }
    audit(&state.pool, Some(&user.user_id), "admin.relay_deleted", Some("relay"), Some(&id), &ip, json!({})).await;
    Ok(Json(json!({"ok": true})))
}

// ---------------------------------------------------------------------------
// Audit logs
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct AuditQuery {
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub limit: String,
    #[serde(default)]
    pub offset: String,
}

async fn list_audit(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<AuditQuery>,
) -> ApiResult<Json<Value>> {
    require_admin(&user)?;
    let limit: i64 = q.limit.parse().unwrap_or(100).clamp(1, 500);
    let offset: i64 = q.offset.parse().unwrap_or(0).max(0);
    let filter = format!("%{}%", q.action.trim());
    let rows = sqlx::query(
        "SELECT a.id, a.actor_user_id, a.action, a.target_type, a.target_id, a.ip, a.detail_json, a.created_at,
                u.nickname AS actor_nickname, u.primary_email AS actor_email
         FROM audit_logs a LEFT JOIN users u ON u.id = a.actor_user_id
         WHERE (? = '%%' OR a.action LIKE ?)
         ORDER BY a.created_at DESC LIMIT ? OFFSET ?",
    )
    .bind(&filter)
    .bind(&filter)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_logs WHERE (? = '%%' OR action LIKE ?)")
        .bind(&filter).bind(&filter).fetch_one(&state.pool).await.unwrap_or(0);
    let items: Vec<Value> = rows.iter().map(|r| json!({
        "id": r.get::<String, _>("id"),
        "actor_user_id": r.get::<Option<String>, _>("actor_user_id"),
        "actor_nickname": r.get::<Option<String>, _>("actor_nickname"),
        "actor_email": r.get::<Option<String>, _>("actor_email"),
        "action": r.get::<String, _>("action"),
        "target_type": r.get::<Option<String>, _>("target_type"),
        "target_id": r.get::<Option<String>, _>("target_id"),
        "ip": r.get::<Option<String>, _>("ip"),
        "detail": serde_json::from_str::<Value>(&r.get::<String, _>("detail_json")).unwrap_or(Value::Null),
        "created_at": r.get::<String, _>("created_at"),
    })).collect();
    Ok(Json(json!({"logs": items, "total": total, "limit": limit, "offset": offset})))
}

// silence unused imports
#[allow(dead_code)]
fn _unused() {
    let _ = email_domain("a@b.c");
}
