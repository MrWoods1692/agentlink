use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use sqlx::Row;

use crate::auth::AuthUser;
use crate::state::AppState;
use crate::util::{now, ApiError, ApiResult};

pub fn public_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/public/stats", get(public_stats))
        .route("/api/v1/public/site-config", get(site_config))
        .route("/api/v1/public/pages/{slug}", get(public_page))
        .route("/api/v1/public/announcements", get(public_announcements))
        .route("/api/v1/announcements", get(console_announcements))
        .route("/api/v1/announcements/{id}/read", post(mark_announcement_read))
}

async fn public_stats(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let total_users: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    let cutoff = (chrono::Utc::now() - chrono::Duration::seconds(60)).to_rfc3339();
    let online_devices: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM devices WHERE is_online = 1 AND last_seen_at >= ?",
    )
    .bind(&cutoff)
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0);
    let total_keys: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM device_keys")
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    let online_relays: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_nodes WHERE status = 'online'")
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    let community_relays: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM relay_nodes WHERE status = 'online' AND is_official = 0")
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
    let relay_bandwidth: f64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(measured_mbps),0) FROM relay_nodes WHERE status = 'online'",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap_or(0.0);
    Ok(Json(json!({
        "total_users": total_users,
        "online_devices": online_devices,
        "total_keys": total_keys,
        "online_relays": online_relays,
        "community_relays": community_relays,
        "relay_bandwidth_mbps": (relay_bandwidth * 10.0).round() / 10.0,
        "server_time": now(),
    })))
}

pub async fn public_site_config(state: &AppState) -> Value {
    let keys = [
        "site_name",
        "site_tagline",
        "admin_contact_email",
        "seo_title",
        "seo_description",
        "seo_keywords",
        "brand_logo_url",
        "favicon_url",
        "register_enabled",
        "captcha_enabled",
        "email_whitelist",
        "download_links",
    ];
    let mut map = serde_json::Map::new();
    for k in keys {
        if let Some(v) = crate::util::get_setting_value(&state.pool, k).await {
            map.insert(k.to_string(), v);
        }
    }
    let github_enabled = crate::util::get_setting_value(&state.pool, "oauth_github")
        .await
        .and_then(|v| v.get("enabled").and_then(|x| x.as_bool()))
        .unwrap_or(false);
    let linuxdo_enabled = crate::util::get_setting_value(&state.pool, "oauth_linuxdo")
        .await
        .and_then(|v| v.get("enabled").and_then(|x| x.as_bool()))
        .unwrap_or(false);
    map.insert(
        "oauth".into(),
        json!({"github": {"enabled": github_enabled}, "linuxdo": {"enabled": linuxdo_enabled}}),
    );
    map.insert("app_version".into(), json!("1.0.0"));
    let config_version: Option<String> = sqlx::query_scalar("SELECT MAX(updated_at) FROM site_settings")
        .fetch_one(&state.pool)
        .await
        .ok()
        .flatten();
    let page_version: Option<String> = sqlx::query_scalar("SELECT MAX(updated_at) FROM page_configs WHERE status = 'published'")
        .fetch_one(&state.pool)
        .await
        .ok()
        .flatten();
    let version = match (config_version, page_version) {
        (Some(a), Some(b)) => if a > b { a } else { b },
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => now(),
    };
    map.insert("config_version".into(), json!(version));
    Value::Object(map)
}

async fn site_config(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(public_site_config(&state).await))
}

async fn public_page(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> ApiResult<Json<Value>> {
    let slug = crate::util::sanitize_text(&slug, 40);
    let rows = sqlx::query("SELECT section_key, content_json, version, updated_at FROM page_configs WHERE page_slug = ? AND status = 'published'")
        .bind(&slug)
        .fetch_all(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let mut sections = serde_json::Map::new();
    let mut version = 1i64;
    let mut updated_at: Option<String> = None;
    for r in rows {
        let key: String = r.get("section_key");
        let content: Value = serde_json::from_str(&r.get::<String, _>("content_json")).unwrap_or(Value::Null);
        version = version.max(r.get::<i64, _>("version"));
        let ts: String = r.get("updated_at");
        if updated_at.as_ref().map(|x| &ts > x).unwrap_or(true) {
            updated_at = Some(ts);
        }
        sections.insert(key, content);
    }
    Ok(Json(json!({
        "slug": slug,
        "version": version,
        "updated_at": updated_at,
        "sections": Value::Object(sections),
    })))
}

fn active_announcement_rows(rows: Vec<sqlx::sqlite::SqliteRow>) -> Vec<Value> {
    rows.into_iter()
        .map(|r| {
            let placements: Value = serde_json::from_str(&r.get::<String, _>("placements_json")).unwrap_or(json!([]));
            json!({
                "id": r.get::<String, _>("id"),
                "title": r.get::<String, _>("title"),
                "content_md": r.get::<String, _>("content_md"),
                "category": r.get::<String, _>("category"),
                "level": r.get::<String, _>("level"),
                "placements": placements,
                "target_scope": r.get::<String, _>("target_scope"),
                "is_pinned": r.get::<i64, _>("is_pinned") != 0,
                "publish_at": r.get::<Option<String>, _>("publish_at"),
                "expire_at": r.get::<Option<String>, _>("expire_at"),
                "created_at": r.get::<String, _>("created_at"),
            })
        })
        .collect()
}

async fn public_announcements(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let now_ts = now();
    let rows = sqlx::query(
        "SELECT id, title, content_md, category, level, placements_json, target_scope, is_pinned, publish_at, expire_at, created_at
         FROM announcements
         WHERE status = 'published' AND target_scope = 'all'
           AND (publish_at IS NULL OR publish_at <= ?) AND (expire_at IS NULL OR expire_at > ?)
         ORDER BY is_pinned DESC, created_at DESC LIMIT 30",
    )
    .bind(&now_ts)
    .bind(&now_ts)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({"announcements": active_announcement_rows(rows)})))
}

async fn console_announcements(
    State(state): State<AppState>,
    user: AuthUser,
) -> ApiResult<Json<Value>> {
    let now_ts = now();
    let rows = sqlx::query(
        "SELECT a.id, a.title, a.content_md, a.category, a.level, a.placements_json, a.target_scope, a.is_pinned,
                a.publish_at, a.expire_at, a.created_at, a.target_user_type_id,
                CASE WHEN r.user_id IS NULL THEN 0 ELSE 1 END AS is_read
         FROM announcements a
         LEFT JOIN announcement_reads r ON r.announcement_id = a.id AND r.user_id = ?
         WHERE a.status = 'published'
           AND (a.publish_at IS NULL OR a.publish_at <= ?) AND (a.expire_at IS NULL OR a.expire_at > ?)
           AND (a.target_scope IN ('all','authenticated') OR (a.target_scope = 'user_type' AND a.target_user_type_id = ?))
         ORDER BY a.is_pinned DESC, a.created_at DESC LIMIT 50",
    )
    .bind(&user.user_id)
    .bind(&now_ts)
    .bind(&now_ts)
    .bind(user.user_type_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let items: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            let placements: Value = serde_json::from_str(&r.get::<String, _>("placements_json")).unwrap_or(json!([]));
            json!({
                "id": r.get::<String, _>("id"),
                "title": r.get::<String, _>("title"),
                "content_md": r.get::<String, _>("content_md"),
                "category": r.get::<String, _>("category"),
                "level": r.get::<String, _>("level"),
                "placements": placements,
                "is_pinned": r.get::<i64, _>("is_pinned") != 0,
                "is_read": r.get::<i64, _>("is_read") != 0,
                "publish_at": r.get::<Option<String>, _>("publish_at"),
                "expire_at": r.get::<Option<String>, _>("expire_at"),
                "created_at": r.get::<String, _>("created_at"),
            })
        })
        .collect();
    Ok(Json(json!({"announcements": items})))
}

async fn mark_announcement_read(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let exists: Option<(String,)> = sqlx::query_as("SELECT id FROM announcements WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if exists.is_none() {
        return Err(ApiError::not_found("公告不存在"));
    }
    sqlx::query("INSERT OR REPLACE INTO announcement_reads (announcement_id, user_id, read_at) VALUES (?, ?, ?)")
        .bind(&id)
        .bind(&user.user_id)
        .bind(now())
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Json(json!({"ok": true})))
}
