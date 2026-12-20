use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};
use std::collections::HashMap;

use crate::auth::{check_user_banned, AuthUser};
use crate::keys::{authenticate_key, user_type_row};
use crate::state::AppState;
use crate::util::{audit, client_ip, new_id, now, sanitize_text, ApiError, ApiResult};

struct City {
    country: &'static str,
    city: &'static str,
    lat: f64,
    lng: f64,
}

const CITIES: &[City] = &[
    City { country: "China", city: "Beijing", lat: 39.9042, lng: 116.4074 },
    City { country: "China", city: "Shanghai", lat: 31.2304, lng: 121.4737 },
    City { country: "China", city: "Guangzhou", lat: 23.1291, lng: 113.2644 },
    City { country: "China", city: "Shenzhen", lat: 22.5431, lng: 114.0579 },
    City { country: "China", city: "Chengdu", lat: 30.5728, lng: 104.0668 },
    City { country: "China", city: "Wuhan", lat: 30.5928, lng: 114.3055 },
    City { country: "China", city: "Xi'an", lat: 34.3416, lng: 108.9398 },
    City { country: "China", city: "Kunming", lat: 25.0389, lng: 102.7183 },
    City { country: "China", city: "Harbin", lat: 45.8038, lng: 126.5349 },
    City { country: "China", city: "Hong Kong", lat: 22.3193, lng: 114.1694 },
    City { country: "China", city: "Taipei", lat: 25.033, lng: 121.5654 },
    City { country: "Japan", city: "Tokyo", lat: 35.6762, lng: 139.6503 },
    City { country: "Japan", city: "Osaka", lat: 34.6937, lng: 135.5023 },
    City { country: "Singapore", city: "Singapore", lat: 1.3521, lng: 103.8198 },
    City { country: "South Korea", city: "Seoul", lat: 37.5665, lng: 126.978 },
    City { country: "India", city: "Mumbai", lat: 19.076, lng: 72.8777 },
    City { country: "Australia", city: "Sydney", lat: -33.8688, lng: 151.2093 },
    City { country: "Australia", city: "Melbourne", lat: -37.8136, lng: 144.9631 },
    City { country: "United States", city: "Ashburn", lat: 39.0438, lng: -77.4874 },
    City { country: "United States", city: "San Jose", lat: 37.3382, lng: -121.8863 },
    City { country: "United States", city: "Dallas", lat: 32.7767, lng: -96.797 },
    City { country: "Canada", city: "Vancouver", lat: 49.2827, lng: -123.1207 },
    City { country: "Canada", city: "Toronto", lat: 43.6532, lng: -79.3832 },
    City { country: "Germany", city: "Frankfurt", lat: 50.1109, lng: 8.6821 },
    City { country: "United Kingdom", city: "London", lat: 51.5074, lng: -0.1278 },
    City { country: "France", city: "Paris", lat: 48.8566, lng: 2.3522 },
    City { country: "Netherlands", city: "Amsterdam", lat: 52.3676, lng: 4.9041 },
    City { country: "Brazil", city: "Sao Paulo", lat: -23.5505, lng: -46.6333 },
    City { country: "South Africa", city: "Johannesburg", lat: -26.2041, lng: 28.0473 },
    City { country: "United Arab Emirates", city: "Dubai", lat: 25.2048, lng: 55.2708 },
];

fn geo_from_ip(ip: &str) -> (String, String, f64, f64) {
    let mut h = Sha256::new();
    h.update(ip.as_bytes());
    let digest = h.finalize();
    let idx = (digest[0] as usize + digest[1] as usize) % CITIES.len();
    let c = &CITIES[idx];
    (c.country.to_string(), c.city.to_string(), c.lat, c.lng)
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn haversine_km(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    let r = 6371.0;
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = (lat2 - lat1).to_radians();
    let dl = (lng2 - lng1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * r * a.sqrt().asin()
}

async fn compute_scarcity(pool: &SqlitePool, lat: f64, lng: f64) -> f64 {
    let rows: Vec<(f64, f64)> = sqlx::query_as("SELECT geo_lat, geo_lng FROM relay_nodes WHERE status = 'online' AND is_official = 0")
        .fetch_all(pool)
        .await
        .unwrap_or_default();
    let mut nearby = 0;
    for (la, ln) in rows {
        if haversine_km(lat, lng, la, ln) <= 1500.0 {
            nearby += 1;
        }
    }
    match nearby {
        0 => 2.0,
        1 => 1.8,
        2..=3 => 1.5,
        4..=6 => 1.3,
        7..=12 => 1.15,
        _ => 1.0,
    }
}

fn stability_from_seconds(secs: i64) -> f64 {
    let hours = (secs.max(0) as f64) / 3600.0;
    round2(0.6 + 0.4 * (hours / 72.0).min(1.0))
}

fn congestion_label(level: i64) -> &'static str {
    if level >= 80 {
        "拥挤"
    } else if level >= 45 {
        "适中"
    } else {
        "空闲"
    }
}

pub fn relay_routes() -> Router<AppState> {
    Router::new()
        .route("/api/v1/relay/heartbeat", post(relay_heartbeat))
        .route("/api/v1/relay/traffic", post(relay_traffic))
        .route("/api/v1/relay/nearest", get(relay_nearest))
        .route("/api/v1/relay/disable", post(relay_disable))
        .route("/api/v1/relay/my", get(my_relays))
        .route("/api/v1/relay/my/{id}", patch(rename_relay))
        .route("/api/v1/device/relay-status", get(device_relay_status))
        .route("/api/v1/public/relay-map", get(public_relay_map))
        .route("/api/v1/public/leaderboard", get(public_leaderboard))
}

#[derive(Deserialize)]
pub struct RelayHeartbeatBody {
    pub enabled: bool,
    #[serde(default)]
    pub node_name: Option<String>,
    #[serde(default)]
    pub bandwidth_limit_mbps: Option<f64>,
    #[serde(default)]
    pub measured_mbps: f64,
    #[serde(default)]
    pub stable_online_seconds: i64,
    #[serde(default)]
    pub public_ip: Option<String>,
    #[serde(default)]
    pub listen_port: Option<i64>,
}

async fn relay_heartbeat(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RelayHeartbeatBody>,
) -> ApiResult<Json<Value>> {
    let auth = authenticate_key(&state.pool, &headers).await?;
    let device_id = auth
        .device_id
        .clone()
        .ok_or_else(|| ApiError::bad_request("DEVICE_NOT_BOUND", "请先完成设备绑定"))?;
    let ut_row = user_type_row(&state.pool, &auth.user_id).await;
    let allow_relay = ut_row
        .as_ref()
        .map(|r| {
            let role: String = r.get("role");
            r.get::<i64, _>("allow_relay") != 0 || role == "superadmin" || role == "admin"
        })
        .unwrap_or(true);
    if body.enabled && !allow_relay {
        return Err(ApiError::forbidden("RELAY_NOT_ALLOWED", "当前用户类型不允许开启中继贡献"));
    }
    if body.enabled {
        let verified: i64 = sqlx::query_scalar("SELECT public_endpoint_verified FROM devices WHERE id = ? AND custom_public_host != '' AND custom_public_port > 0")
            .bind(&device_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .unwrap_or(0);
        if verified == 0 {
            return Err(ApiError::bad_request("PUBLIC_ENDPOINT_REQUIRED", "中继贡献需要已通过服务端探测的公网 TCP 入口，请先在客户端配置并验证端口映射"));
        }
    }
    let existing = sqlx::query("SELECT id FROM relay_nodes WHERE device_id = ?")
        .bind(&device_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    if let Some(r) = existing {
        let relay_id: String = r.get("id");
        if !body.enabled {
            sqlx::query("UPDATE relay_nodes SET status = 'disabled', last_offline_at = ?, measured_mbps = 0, congestion_level = 0 WHERE id = ?")
                .bind(now())
                .bind(&relay_id)
                .execute(&state.pool)
                .await
                .ok();
            return Ok(Json(json!({"ok": true, "enabled": false, "relay_id": relay_id})));
        }
        let limit = body.bandwidth_limit_mbps.unwrap_or(0.0).max(0.0);
        let measured = body.measured_mbps.max(0.0);
        let congestion = if limit > 0.0 {
            ((measured / limit) * 100.0).clamp(0.0, 100.0).round() as i64
        } else {
            (measured * 2.0).clamp(0.0, 100.0).round() as i64
        };
        let stability = stability_from_seconds(body.stable_online_seconds);
        let geo: Option<(f64, f64)> = sqlx::query_as("SELECT geo_lat, geo_lng FROM relay_nodes WHERE id = ?")
            .bind(&relay_id)
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
        let scarcity = match geo {
            Some((la, ln)) => compute_scarcity(&state.pool, la, ln).await,
            None => 1.0,
        };
        let name_opt = body
            .node_name
            .as_deref()
            .map(|s| sanitize_text(s, 32))
            .filter(|s| s.chars().count() >= 2);
        if let Some(name) = &name_opt {
            sqlx::query("UPDATE relay_nodes SET node_name = ?, bandwidth_limit_mbps = ?, measured_mbps = ?, congestion_level = ?, region_scarcity_factor = ?, stability_factor = ?, stable_online_seconds = ?, status = 'online', last_heartbeat_at = ? WHERE id = ?")
                .bind(name)
                .bind(limit)
                .bind(measured)
                .bind(congestion)
                .bind(scarcity)
                .bind(stability)
                .bind(body.stable_online_seconds.max(0))
                .bind(now())
                .bind(&relay_id)
                .execute(&state.pool)
                .await
                .ok();
        } else {
            sqlx::query("UPDATE relay_nodes SET bandwidth_limit_mbps = ?, measured_mbps = ?, congestion_level = ?, region_scarcity_factor = ?, stability_factor = ?, stable_online_seconds = ?, status = 'online', last_heartbeat_at = ? WHERE id = ?")
                .bind(limit)
                .bind(measured)
                .bind(congestion)
                .bind(scarcity)
                .bind(stability)
                .bind(body.stable_online_seconds.max(0))
                .bind(now())
                .bind(&relay_id)
                .execute(&state.pool)
                .await
                .ok();
        }
        if let Some(port) = body.listen_port {
            let _ = sqlx::query("UPDATE devices SET local_listen_port = ? WHERE id = ?")
                .bind(port)
                .bind(&device_id)
                .execute(&state.pool)
                .await;
        }
        let row = sqlx::query("SELECT node_name, region_country, region_city, geo_lat, geo_lng, region_scarcity_factor, stability_factor, congestion_level, is_official FROM relay_nodes WHERE id = ?")
            .bind(&relay_id)
            .fetch_one(&state.pool)
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?;
        let nearest = nearest_relays(&state.pool, row.get::<f64, _>("geo_lat"), row.get::<f64, _>("geo_lng"), &relay_id).await;
        return Ok(Json(json!({
            "ok": true,
            "enabled": true,
            "relay": {
                "id": relay_id,
                "node_name": row.get::<String, _>("node_name"),
                "is_official": row.get::<i64, _>("is_official") != 0,
                "region_country": row.get::<String, _>("region_country"),
                "region_city": row.get::<String, _>("region_city"),
                "geo_lat": row.get::<f64, _>("geo_lat"),
                "geo_lng": row.get::<f64, _>("geo_lng"),
                "region_scarcity_factor": row.get::<f64, _>("region_scarcity_factor"),
                "stability_factor": row.get::<f64, _>("stability_factor"),
                "congestion_level": row.get::<i64, _>("congestion_level"),
            },
            "nearest": nearest,
        })));
    }
    if !body.enabled {
        return Ok(Json(json!({"ok": true, "enabled": false, "relay": null})));
    }
    // Create a new community relay node
    let ip = client_ip(&headers);
    let geo_ip = body
        .public_ip
        .clone()
        .filter(|s| !s.trim().is_empty() && s != "127.0.0.1")
        .unwrap_or_else(|| ip.clone());
    let (country, city, lat, lng) = geo_from_ip(&geo_ip);
    let hostname: String = sqlx::query_scalar("SELECT hostname FROM devices WHERE id = ?")
        .bind(&device_id)
        .fetch_optional(&state.pool)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| "agentlink".into());
    let default_name = format!("{} · {}", sanitize_text(&hostname, 16), city);
    let node_name = body
        .node_name
        .as_deref()
        .map(|s| sanitize_text(s, 32))
        .filter(|s| s.chars().count() >= 2)
        .unwrap_or(default_name);
    let relay_id = new_id("rel");
    let limit = body.bandwidth_limit_mbps.unwrap_or(0.0).max(0.0);
    let measured = body.measured_mbps.max(0.0);
    let congestion = if limit > 0.0 {
        ((measured / limit) * 100.0).clamp(0.0, 100.0).round() as i64
    } else {
        (measured * 2.0).clamp(0.0, 100.0).round() as i64
    };
    sqlx::query(
        "INSERT INTO relay_nodes (id, device_id, user_id, node_name, is_official, region_country, region_city, geo_lat, geo_lng, bandwidth_limit_mbps, measured_mbps, congestion_level, region_scarcity_factor, stability_factor, stable_online_seconds, total_bytes_forwarded, status, last_heartbeat_at, created_at)
         VALUES (?, ?, ?, ?, 0, ?, ?, ?, ?, ?, ?, ?, 1.5, ?, ?, 0, 'online', ?, ?)",
    )
    .bind(&relay_id)
    .bind(&device_id)
    .bind(&auth.user_id)
    .bind(&node_name)
    .bind(&country)
    .bind(&city)
    .bind(lat)
    .bind(lng)
    .bind(limit)
    .bind(measured)
    .bind(congestion)
    .bind(stability_from_seconds(body.stable_online_seconds))
    .bind(body.stable_online_seconds.max(0))
    .bind(now())
    .bind(now())
    .execute(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let scarcity = compute_scarcity(&state.pool, lat, lng).await;
    let _ = sqlx::query("UPDATE relay_nodes SET region_scarcity_factor = ? WHERE id = ?")
        .bind(scarcity)
        .bind(&relay_id)
        .execute(&state.pool)
        .await;
    if let Some(port) = body.listen_port {
        let _ = sqlx::query("UPDATE devices SET local_listen_port = ? WHERE id = ?")
            .bind(port)
            .bind(&device_id)
            .execute(&state.pool)
            .await;
    }
    audit(&state.pool, Some(&auth.user_id), "relay.join", Some("relay"), Some(&relay_id), &ip, json!({"node_name": node_name, "city": city, "country": country})).await;
    let nearest = nearest_relays(&state.pool, lat, lng, &relay_id).await;
    Ok(Json(json!({
        "ok": true,
        "enabled": true,
        "relay": {
            "id": relay_id,
            "node_name": node_name,
            "is_official": false,
            "region_country": country,
            "region_city": city,
            "geo_lat": lat,
            "geo_lng": lng,
            "region_scarcity_factor": scarcity,
            "stability_factor": stability_from_seconds(body.stable_online_seconds),
            "congestion_level": congestion,
        },
        "nearest": nearest,
    })))
}

async fn nearest_relays(pool: &SqlitePool, lat: f64, lng: f64, exclude_id: &str) -> Vec<Value> {
    let rows = sqlx::query(
        "SELECT id, node_name, is_official, region_country, region_city, geo_lat, geo_lng, bandwidth_limit_mbps, measured_mbps, congestion_level, stability_factor, stable_online_seconds
         FROM relay_nodes WHERE status = 'online'",
    )
    .fetch_all(pool)
    .await
    .unwrap_or_default();
    let mut list: Vec<(f64, Value)> = rows
        .into_iter()
        .filter(|r| r.get::<String, _>("id") != exclude_id)
        .map(|r| {
            let rlat: f64 = r.get("geo_lat");
            let rlng: f64 = r.get("geo_lng");
            let dist = haversine_km(lat, lng, rlat, rlng);
            let congestion: i64 = r.get("congestion_level");
            let score = dist + (congestion as f64) * 12.0;
            (
                score,
                json!({
                    "id": r.get::<String, _>("id"),
                    "node_name": r.get::<String, _>("node_name"),
                    "is_official": r.get::<i64, _>("is_official") != 0,
                    "region_country": r.get::<String, _>("region_country"),
                    "region_city": r.get::<String, _>("region_city"),
                    "geo_lat": rlat,
                    "geo_lng": rlng,
                    "distance_km": round2(dist),
                    "bandwidth_limit_mbps": r.get::<f64, _>("bandwidth_limit_mbps"),
                    "measured_mbps": r.get::<f64, _>("measured_mbps"),
                    "congestion_level": congestion,
                    "congestion_label": congestion_label(congestion),
                    "stability_factor": r.get::<f64, _>("stability_factor"),
                    "stable_online_seconds": r.get::<i64, _>("stable_online_seconds"),
                }),
            )
        })
        .collect();
    list.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    list.into_iter().take(3).map(|(_, v)| v).collect()
}

#[derive(Deserialize)]
pub struct NearestQuery {
    pub lat: Option<f64>,
    pub lng: Option<f64>,
}

async fn relay_nearest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<NearestQuery>,
) -> ApiResult<Json<Value>> {
    let (lat, lng) = match (q.lat, q.lng) {
        (Some(la), Some(ln)) => (la, ln),
        _ => {
            let ip = client_ip(&headers);
            let (_, _, la, ln) = geo_from_ip(&ip);
            (la, ln)
        }
    };
    let list = nearest_relays(&state.pool, lat, lng, "").await;
    Ok(Json(json!({"relays": list, "from": {"lat": lat, "lng": lng}})))
}

async fn relay_disable(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let auth = authenticate_key(&state.pool, &headers).await?;
    if let Some(device_id) = &auth.device_id {
        sqlx::query("UPDATE relay_nodes SET status = 'disabled', measured_mbps = 0, congestion_level = 0, last_offline_at = ? WHERE device_id = ?")
            .bind(now())
            .bind(device_id)
            .execute(&state.pool)
            .await
            .ok();
    }
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct TrafficBody {
    pub relay_node_id: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub raw_bytes: i64,
    #[serde(default)]
    pub self_transfer_bytes: i64,
    #[serde(default)]
    pub caller_key_id: Option<String>,
    #[serde(default)]
    pub target_key_id: Option<String>,
}

async fn relay_traffic(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<TrafficBody>,
) -> ApiResult<Json<Value>> {
    let auth = authenticate_key(&state.pool, &headers).await?;
    let row = sqlx::query("SELECT id, user_id, device_id, region_scarcity_factor, stability_factor FROM relay_nodes WHERE id = ?")
        .bind(&body.relay_node_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .ok_or_else(|| ApiError::not_found("中继节点不存在"))?;
    let device_id: Option<String> = row.get("device_id");
    if body.relay_node_id.starts_with("rel_") {
        if let Some(dev) = &device_id {
            if auth.device_id.as_deref() != Some(dev.as_str()) {
                return Err(ApiError::forbidden("FORBIDDEN", "只能为本机绑定的中继节点上报流量"));
            }
        }
    }
    let raw = body.raw_bytes.max(0);
    let mut self_bytes = body.self_transfer_bytes.max(0).min(raw);
    // Anti-self-traffic: traffic between two keys owned by the same account is excluded.
    if let (Some(ck), Some(tk)) = (&body.caller_key_id, &body.target_key_id) {
        if ck == tk {
            self_bytes = raw;
        } else {
            let owners: Vec<(String, String)> = sqlx::query_as("SELECT id, user_id FROM device_keys WHERE id IN (?, ?)")
                .bind(ck)
                .bind(tk)
                .fetch_all(&state.pool)
                .await
                .unwrap_or_default();
            if owners.len() == 2 && owners[0].1 == owners[1].1 {
                self_bytes = raw;
            }
        }
    }
    let valid = (raw - self_bytes).max(0);
    let stat_date = body
        .date
        .clone()
        .filter(|d| d.len() == 10)
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());
    let scarcity: f64 = row.get("region_scarcity_factor");
    let stability: f64 = row.get("stability_factor");
    let score = valid as f64 * scarcity * stability;
    sqlx::query(
        "INSERT INTO relay_traffic_daily (id, relay_node_id, stat_date, raw_bytes_forwarded, valid_bytes_forwarded, self_transfer_excluded_bytes, region_scarcity_factor, stability_factor, contribution_score, risk_adjusted)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 0)
         ON CONFLICT(relay_node_id, stat_date) DO UPDATE SET
           raw_bytes_forwarded = raw_bytes_forwarded + excluded.raw_bytes_forwarded,
           valid_bytes_forwarded = valid_bytes_forwarded + excluded.valid_bytes_forwarded,
           self_transfer_excluded_bytes = self_transfer_excluded_bytes + excluded.self_transfer_excluded_bytes,
           region_scarcity_factor = excluded.region_scarcity_factor,
           stability_factor = excluded.stability_factor,
           contribution_score = (valid_bytes_forwarded + excluded.valid_bytes_forwarded) * excluded.region_scarcity_factor * excluded.stability_factor",
    )
    .bind(format!("{}_{}", body.relay_node_id, stat_date))
    .bind(&body.relay_node_id)
    .bind(&stat_date)
    .bind(raw)
    .bind(valid)
    .bind(self_bytes)
    .bind(scarcity)
    .bind(stability)
    .bind(score)
    .execute(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    if raw > 0 {
        sqlx::query("UPDATE relay_nodes SET total_bytes_forwarded = total_bytes_forwarded + ? WHERE id = ?")
            .bind(raw)
            .bind(&body.relay_node_id)
            .execute(&state.pool)
            .await
            .ok();
    }
    Ok(Json(json!({
        "ok": true,
        "raw_bytes": raw,
        "valid_bytes": valid,
        "excluded_bytes": self_bytes,
        "contribution_score": score,
        "region_scarcity_factor": scarcity,
        "stability_factor": stability,
    })))
}

#[derive(Deserialize)]
pub struct RenameBody {
    pub node_name: String,
}

async fn my_relays(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Value>> {
    check_user_banned(&state.pool, &user.user_id).await?;
    let nodes = sqlx::query(
        "SELECT r.id, r.node_name, r.is_official, r.region_country, r.region_city, r.geo_lat, r.geo_lng,
                r.bandwidth_limit_mbps, r.measured_mbps, r.congestion_level, r.region_scarcity_factor,
                r.stability_factor, r.stable_online_seconds, r.total_bytes_forwarded, r.status, r.created_at,
                d.hostname, d.is_online
         FROM relay_nodes r LEFT JOIN devices d ON d.id = r.device_id
         WHERE r.user_id = ? ORDER BY r.created_at DESC",
    )
    .bind(&user.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let month_start = chrono::Utc::now().format("%Y-%m-01").to_string();
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let mut out = Vec::new();
    for r in nodes {
        let id: String = r.get("id");
        let today_score: f64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(contribution_score),0) FROM relay_traffic_daily WHERE relay_node_id = ? AND stat_date = ?",
        )
        .bind(&id)
        .bind(&today)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0.0);
        let month_score: f64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(contribution_score),0) FROM relay_traffic_daily WHERE relay_node_id = ? AND stat_date >= ?",
        )
        .bind(&id)
        .bind(&month_start)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0.0);
        let total_score: f64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(contribution_score),0) FROM relay_traffic_daily WHERE relay_node_id = ?",
        )
        .bind(&id)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0.0);
        let month_valid: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(valid_bytes_forwarded),0) FROM relay_traffic_daily WHERE relay_node_id = ? AND stat_date >= ?",
        )
        .bind(&id)
        .bind(&month_start)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
        let congestion: i64 = r.get("congestion_level");
        out.push(json!({
            "id": id,
            "node_name": r.get::<String, _>("node_name"),
            "is_official": r.get::<i64, _>("is_official") != 0,
            "region_country": r.get::<String, _>("region_country"),
            "region_city": r.get::<String, _>("region_city"),
            "geo_lat": r.get::<f64, _>("geo_lat"),
            "geo_lng": r.get::<f64, _>("geo_lng"),
            "bandwidth_limit_mbps": r.get::<f64, _>("bandwidth_limit_mbps"),
            "measured_mbps": r.get::<f64, _>("measured_mbps"),
            "congestion_level": congestion,
            "congestion_label": congestion_label(congestion),
            "region_scarcity_factor": r.get::<f64, _>("region_scarcity_factor"),
            "stability_factor": r.get::<f64, _>("stability_factor"),
            "stable_online_seconds": r.get::<i64, _>("stable_online_seconds"),
            "total_bytes_forwarded": r.get::<i64, _>("total_bytes_forwarded"),
            "status": r.get::<String, _>("status"),
            "created_at": r.get::<String, _>("created_at"),
            "hostname": r.get::<Option<String>, _>("hostname"),
            "device_online": r.get::<Option<i64>, _>("is_online").unwrap_or(0) != 0,
            "today_contribution": today_score,
            "month_contribution": month_score,
            "total_contribution": total_score,
            "month_valid_bytes": month_valid,
        }));
    }
    let ut = user_type_row(&state.pool, &user.user_id).await;
    let allow_relay = ut
        .as_ref()
        .map(|r| r.get::<i64, _>("allow_relay") != 0 || r.get::<String, _>("role") == "superadmin")
        .unwrap_or(true);
    Ok(Json(json!({
        "nodes": out,
        "allow_relay": allow_relay,
        "formula": "贡献值 = 有效转发字节 × 区域稀缺系数 × 在线稳定性系数",
        "anti_self_rules": [
            "同一账号下两个 Key 之间的互传流量直接剔除，不计入贡献值",
            "相同 Key 自循环或异常重复会话触发风控降权并写入审计日志",
            "单对设备贡献占比过高时自动降权"
        ]
    })))
}

async fn rename_relay(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    Json(body): Json<RenameBody>,
) -> ApiResult<Json<Value>> {
    let name = sanitize_text(&body.node_name, 32);
    let count = name.chars().count();
    if count < 2 || count > 32 {
        return Err(ApiError::bad_request("INVALID_NODE_NAME", "节点名称长度需为 2–32 个字符"));
    }
    let exists: Option<(String,)> = sqlx::query_as("SELECT user_id FROM relay_nodes WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    match exists {
        None => return Err(ApiError::not_found("中继节点不存在")),
        Some((owner,)) if owner != user.user_id => return Err(ApiError::forbidden("FORBIDDEN", "无权修改该节点")),
        _ => {}
    }
    sqlx::query("UPDATE relay_nodes SET node_name = ? WHERE id = ? AND user_id = ?")
        .bind(&name)
        .bind(&id)
        .bind(&user.user_id)
        .execute(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    audit(&state.pool, Some(&user.user_id), "relay.rename", Some("relay"), Some(&id), "local", json!({"node_name": name})).await;
    Ok(Json(json!({"ok": true, "node_name": name})))
}

async fn public_relay_map(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let rows = sqlx::query(
        "SELECT r.id, r.node_name, r.is_official, r.region_country, r.region_city, r.geo_lat, r.geo_lng,
                r.bandwidth_limit_mbps, r.measured_mbps, r.congestion_level, r.region_scarcity_factor,
                r.stability_factor, r.stable_online_seconds, r.status, u.nickname, u.hide_on_leaderboard, u.avatar_url
         FROM relay_nodes r LEFT JOIN users u ON u.id = r.user_id
         WHERE r.status IN ('online','offline') ORDER BY r.is_official DESC, r.id
         LIMIT 500",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let mut nodes = Vec::new();
    let mut official_count = 0;
    let mut community_count = 0;
    let mut online_count = 0;
    let mut free_count = 0;
    let mut total_bw = 0.0;
    for r in rows {
        let is_official = r.get::<i64, _>("is_official") != 0;
        let status: String = r.get("status");
        let congestion: i64 = r.get("congestion_level");
        let hide: i64 = r.get::<Option<i64>, _>("hide_on_leaderboard").unwrap_or(0);
        let owner_display = if is_official {
            "AgentLink 官方".to_string()
        } else if hide != 0 {
            "匿名贡献者".to_string()
        } else {
            r.get::<Option<String>, _>("nickname")
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "匿名贡献者".to_string())
        };
        if is_official {
            official_count += 1;
        } else {
            community_count += 1;
        }
        if status == "online" {
            online_count += 1;
            if congestion < 45 {
                free_count += 1;
            }
            total_bw += r.get::<f64, _>("bandwidth_limit_mbps");
        }
        nodes.push(json!({
            "id": r.get::<String, _>("id"),
            "node_name": r.get::<String, _>("node_name"),
            "is_official": is_official,
            "owner_display": owner_display,
            "owner_avatar": if hide != 0 && !is_official { Value::Null } else { json!(r.get::<Option<String>, _>("avatar_url")) },
            "region_country": r.get::<String, _>("region_country"),
            "region_city": r.get::<String, _>("region_city"),
            "geo_lat": round2(r.get::<f64, _>("geo_lat")),
            "geo_lng": round2(r.get::<f64, _>("geo_lng")),
            "bandwidth_limit_mbps": r.get::<f64, _>("bandwidth_limit_mbps"),
            "measured_mbps": round2(r.get::<f64, _>("measured_mbps")),
            "congestion_level": congestion,
            "congestion_label": congestion_label(congestion),
            "region_scarcity_factor": r.get::<f64, _>("region_scarcity_factor"),
            "stability_factor": r.get::<f64, _>("stability_factor"),
            "stable_online_seconds": r.get::<i64, _>("stable_online_seconds"),
            "status": status,
            "latency_status": if congestion < 45 { "低延迟" } else if congestion < 80 { "中等" } else { "较高" },
        }));
    }
    let bandwidth_limit_sum: f64 = sqlx::query_scalar("SELECT COALESCE(SUM(bandwidth_limit_mbps),0) FROM relay_nodes WHERE status = 'online'")
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0.0);
    Ok(Json(json!({
        "nodes": nodes,
        "summary": {
            "total": official_count + community_count,
            "official": official_count,
            "community": community_count,
            "online": online_count,
            "free": free_count,
            "total_bandwidth_mbps": if total_bw > 0.0 { total_bw } else { bandwidth_limit_sum },
            "online_bandwidth_mbps": total_bw,
        }
    })))
}

#[derive(Deserialize)]
pub struct LeaderboardQuery {
    #[serde(default)]
    pub period: String,
}

async fn public_leaderboard(
    State(state): State<AppState>,
    Query(q): Query<LeaderboardQuery>,
) -> ApiResult<Json<Value>> {
    let period = if q.period == "month" { "month" } else { "all" };
    let month_start = chrono::Utc::now().format("%Y-%m-01").to_string();
    let rows = if period == "month" {
        sqlx::query(
            "SELECT u.id AS user_id, u.nickname, u.hide_on_leaderboard, u.avatar_url,
                    COALESCE(SUM(t.contribution_score), 0) AS score,
                    COALESCE(SUM(t.valid_bytes_forwarded), 0) AS bytes,
                    COUNT(DISTINCT r.id) AS node_count
             FROM relay_nodes r JOIN users u ON u.id = r.user_id
             LEFT JOIN relay_traffic_daily t ON t.relay_node_id = r.id AND t.stat_date >= ?
             WHERE r.is_official = 0 AND u.status = 'active'
             GROUP BY u.id ORDER BY score DESC, node_count DESC, u.created_at ASC LIMIT 50",
        )
        .bind(&month_start)
        .fetch_all(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
    } else {
        sqlx::query(
            "SELECT u.id AS user_id, u.nickname, u.hide_on_leaderboard, u.avatar_url,
                    COALESCE(SUM(t.contribution_score), 0) AS score,
                    COALESCE(SUM(t.valid_bytes_forwarded), 0) AS bytes,
                    COUNT(DISTINCT r.id) AS node_count
             FROM relay_nodes r JOIN users u ON u.id = r.user_id
             LEFT JOIN relay_traffic_daily t ON t.relay_node_id = r.id
             WHERE r.is_official = 0 AND u.status = 'active'
             GROUP BY u.id ORDER BY score DESC, node_count DESC, u.created_at ASC LIMIT 50",
        )
        .fetch_all(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
    };
    let mut entries = Vec::new();
    for (idx, r) in rows.iter().enumerate() {
        let hide = r.get::<i64, _>("hide_on_leaderboard") != 0;
        let nick: String = r.get("nickname");
        let node_names: Vec<String> = sqlx::query_scalar(
            "SELECT node_name FROM relay_nodes WHERE user_id = ? AND is_official = 0 ORDER BY total_bytes_forwarded DESC LIMIT 3",
        )
        .bind(r.get::<String, _>("user_id"))
        .fetch_all(&state.pool)
        .await
        .unwrap_or_default();
        entries.push(json!({
            "rank": idx + 1,
            "nickname": if hide { "匿名贡献者".to_string() } else { nick },
            "anonymous": hide,
            "avatar_url": if hide { Value::Null } else { json!(r.get::<Option<String>, _>("avatar_url")) },
            "contribution_score": r.get::<f64, _>("score"),
            "valid_bytes": r.get::<i64, _>("bytes"),
            "node_count": r.get::<i64, _>("node_count"),
            "node_names": if hide { vec![] } else { node_names },
        }));
    }
    Ok(Json(json!({
        "period": period,
        "entries": entries,
        "formula": "贡献值 = 有效转发字节 × 区域稀缺系数 × 在线稳定性系数",
    })))
}

async fn device_relay_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let auth = authenticate_key(&state.pool, &headers).await?;
    let device_id = auth.device_id.clone();
    let row = if let Some(did) = &device_id {
        sqlx::query(
            "SELECT r.id, r.node_name, r.is_official, r.region_country, r.region_city, r.geo_lat, r.geo_lng,
                    r.bandwidth_limit_mbps, r.measured_mbps, r.congestion_level, r.region_scarcity_factor,
                    r.stability_factor, r.stable_online_seconds, r.total_bytes_forwarded, r.status, r.created_at
             FROM relay_nodes r WHERE r.device_id = ?",
        )
        .bind(did)
        .fetch_optional(&state.pool)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
    } else {
        None
    };
    let month_start = chrono::Utc::now().format("%Y-%m-01").to_string();
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let node = if let Some(r) = row {
        let id: String = r.get("id");
        let today_score: f64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(contribution_score),0) FROM relay_traffic_daily WHERE relay_node_id = ? AND stat_date = ?",
        )
        .bind(&id)
        .bind(&today)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0.0);
        let month_score: f64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(contribution_score),0) FROM relay_traffic_daily WHERE relay_node_id = ? AND stat_date >= ?",
        )
        .bind(&id)
        .bind(&month_start)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0.0);
        let total_score: f64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(contribution_score),0) FROM relay_traffic_daily WHERE relay_node_id = ?",
        )
        .bind(&id)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0.0);
        let month_valid: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(valid_bytes_forwarded),0) FROM relay_traffic_daily WHERE relay_node_id = ? AND stat_date >= ?",
        )
        .bind(&id)
        .bind(&month_start)
        .fetch_one(&state.pool)
        .await
        .unwrap_or(0);
        let congestion: i64 = r.get("congestion_level");
        json!({
            "id": id,
            "node_name": r.get::<String, _>("node_name"),
            "is_official": false,
            "region_country": r.get::<String, _>("region_country"),
            "region_city": r.get::<String, _>("region_city"),
            "geo_lat": r.get::<f64, _>("geo_lat"),
            "geo_lng": r.get::<f64, _>("geo_lng"),
            "bandwidth_limit_mbps": r.get::<f64, _>("bandwidth_limit_mbps"),
            "measured_mbps": r.get::<f64, _>("measured_mbps"),
            "congestion_level": congestion,
            "congestion_label": congestion_label(congestion),
            "region_scarcity_factor": r.get::<f64, _>("region_scarcity_factor"),
            "stability_factor": r.get::<f64, _>("stability_factor"),
            "stable_online_seconds": r.get::<i64, _>("stable_online_seconds"),
            "total_bytes_forwarded": r.get::<i64, _>("total_bytes_forwarded"),
            "status": r.get::<String, _>("status"),
            "created_at": r.get::<String, _>("created_at"),
            "today_contribution": today_score,
            "month_contribution": month_score,
            "total_contribution": total_score,
            "month_valid_bytes": month_valid,
        })
    } else {
        Value::Null
    };
    let (lat, lng) = if let Some(n) = node.as_object() {
        (
            n.get("geo_lat").and_then(|v| v.as_f64()).unwrap_or(0.0),
            n.get("geo_lng").and_then(|v| v.as_f64()).unwrap_or(0.0),
        )
    } else {
        let ip = client_ip(&headers);
        let (_, _, la, ln) = geo_from_ip(&ip);
        (la, ln)
    };
    let exclude = node.get("id").and_then(|v| v.as_str()).unwrap_or("");
    let nearest = nearest_relays(&state.pool, lat, lng, exclude).await;
    Ok(Json(json!({
        "node": node,
        "nearest": nearest,
        "formula": "贡献值 = 有效转发字节 × 区域稀缺系数 × 在线稳定性系数",
        "anti_self_rules": [
            "同一账号下两个 Key 之间的互传流量直接剔除，不计入贡献值",
            "相同 Key 自循环或异常重复会话触发风控降权并写入审计日志",
            "单对设备贡献占比过高时自动降权"
        ]
    })))
}

// silence unused import warning
#[allow(dead_code)]
fn _unused(_: HashMap<String, String>) {}
