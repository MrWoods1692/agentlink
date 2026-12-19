mod account;
mod admin;
mod agent;
mod auth;
mod db;
mod device_ws;
mod keys;
mod mailer;
mod public;
mod relay;
mod state;
mod util;

use axum::extract::State;
use axum::http::{header, HeaderValue, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::{Json, Router};
use serde_json::json;
use std::net::SocketAddr;
use std::path::PathBuf;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

use state::AppState;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "agentlink_server=info,tower_http=warn".into()),
        )
        .init();

    let port: u16 = std::env::var("PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(8080);
    let data_dir = std::env::var("AGENTLINK_DATA_DIR").unwrap_or_else(|_| "data".to_string());
    std::fs::create_dir_all(&data_dir)?;
    let avatars_dir = PathBuf::from(&data_dir).join("avatars");
    std::fs::create_dir_all(&avatars_dir)?;
    let db_path = PathBuf::from(&data_dir).join("agentlink.db");
    let db_path_str = db_path.to_string_lossy().to_string();

    let pool = db::init_db(&db_path_str).await?;
    db::seed(&pool).await?;

    let public_url = std::env::var("AGENTLINK_PUBLIC_URL")
        .unwrap_or_else(|_| format!("http://127.0.0.1:{}", port));
    let state = state::make_app_state(pool, data_dir.clone(), port, public_url);

    // Background stale-device sweeper
    tokio::spawn(device_ws::offline_sweeper(state.clone()));

    let web_dir = find_web_dir();
    tracing::info!("serving web from {}", web_dir);
    let index_file = PathBuf::from(&web_dir).join("index.html");
    let serve_dir = ServeDir::new(&web_dir).fallback(ServeFile::new(&index_file));
    let uploads = ServeDir::new(&avatars_dir);

    let api_router = Router::new()
        .merge(auth::auth_routes())
        .merge(keys::keys_routes())
        .merge(device_ws::device_routes())
        .merge(agent::agent_routes())
        .merge(relay::relay_routes())
        .merge(public::public_routes())
        .merge(account::account_routes())
        .merge(admin::admin_routes())
        .route("/api/{*rest}", any(api_not_found))
        .route("/ws/{*rest}", any(ws_not_found))
        .route("/healthz", axum::routing::get(healthz))
        .nest_service("/uploads/avatars", uploads);

    let app = Router::new()
        .merge(api_router)
        .fallback_service(serve_dir)
        .with_state(state)
        .layer(CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any))
        .layer(middleware::from_fn(security_headers))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ));

    let bind_host = std::env::var("AGENTLINK_BIND_ADDR").unwrap_or_else(|_| "0.0.0.0".to_string());
    let bind_ip: std::net::IpAddr = bind_host.parse().unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
    let addr: SocketAddr = (bind_ip, port).into();
    tracing::info!("AgentLink server listening on http://{}:{}", bind_ip, port);
    println!("\n  AgentLink server ready");
    println!("  URL:        http://{}:{}", bind_ip, port);
    if std::env::var("AGENTLINK_ADMIN_EMAIL").is_ok() {
        println!("  Admin:      bootstrap from AGENTLINK_ADMIN_* environment (no default account)");
    } else {
        println!("  Admin:      none configured; register a user then promote it, or set AGENTLINK_ADMIN_*");
    }
    println!("  Database:   {}\n", db_path_str);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

fn find_web_dir() -> String {
    if let Ok(dir) = std::env::var("AGENTLINK_WEB_DIR") {
        return dir;
    }
    for candidate in ["web", "../web", "../../web"] {
        if std::path::Path::new(candidate).join("index.html").exists() {
            return candidate.to_string();
        }
    }
    "web".to_string()
}

async fn api_not_found() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        Json(json!({"error": "NOT_FOUND", "message": "API 路由不存在"})),
    )
}

async fn ws_not_found() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        Json(json!({"error": "NOT_FOUND", "message": "WebSocket 路由不存在"})),
    )
}

async fn healthz(State(state): State<AppState>) -> impl IntoResponse {
    let devices = state.hub.devices.lock().await.len();
    Json(json!({"ok": true, "online_devices": devices, "server_time": util::now()}))
}

async fn security_headers(req: Request<axum::body::Body>, next: Next) -> Response {
    let path = req.uri().path().to_string();
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.insert("x-frame-options", HeaderValue::from_static("DENY"));
    headers.insert("referrer-policy", HeaderValue::from_static("strict-origin-when-cross-origin"));
    headers.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    if !path.starts_with("/api/") && !path.starts_with("/uploads/") {
        let csp = "default-src 'self'; script-src 'self' 'unsafe-inline' https://cdn.jsdelivr.net; style-src 'self' 'unsafe-inline' https://cdn.jsdelivr.net; img-src 'self' data: blob: https:; font-src 'self' data:; connect-src 'self' ws: wss:; frame-ancestors 'none'";
        if let Ok(v) = HeaderValue::from_str(csp) {
            headers.insert("content-security-policy", v);
        }
    }
    resp
}
