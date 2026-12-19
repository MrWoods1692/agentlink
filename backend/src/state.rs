use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use hkdf::Hkdf;
use sha2::Sha256;
use sqlx::SqlitePool;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot, Mutex};
use x25519_dalek::{PublicKey, StaticSecret};

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub hub: Arc<Hub>,
    pub http: reqwest::Client,
    pub data_dir: String,
    pub port: u16,
    pub public_url: String,
    pub cookie_secure: bool,
}

pub struct Hub {
    pub devices: Mutex<HashMap<String, Arc<DeviceConn>>>,
    pub pending: Mutex<HashMap<String, oneshot::Sender<serde_json::Value>>>,
    pub pty_sessions: Mutex<HashMap<String, PtyBridge>>,
    pub used_nonces: Mutex<HashMap<String, i64>>,
    pub login_failures: Mutex<HashMap<String, (u32, i64)>>,
    pub rate_windows: Mutex<HashMap<String, VecDeque<i64>>>,
}

impl Hub {
    pub fn new() -> Self {
        Self {
            devices: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            pty_sessions: Mutex::new(HashMap::new()),
            used_nonces: Mutex::new(HashMap::new()),
            login_failures: Mutex::new(HashMap::new()),
            rate_windows: Mutex::new(HashMap::new()),
        }
    }

    /// Sliding-window rate limiter (per-minute). limit == 0 means unlimited.
    pub async fn check_rate(&self, key: &str, limit_per_min: u32) -> bool {
        if limit_per_min == 0 {
            return true;
        }
        let now_ms = chrono::Utc::now().timestamp_millis();
        let mut map = self.rate_windows.lock().await;
        let q = map.entry(key.to_string()).or_default();
        while let Some(front) = q.front() {
            if now_ms - *front > 60_000 {
                q.pop_front();
            } else {
                break;
            }
        }
        if q.len() >= limit_per_min as usize {
            return false;
        }
        q.push_back(now_ms);
        true
    }

    /// Record a nonce for replay protection. Returns false if already used.
    pub async fn use_nonce(&self, key: &str, ttl_secs: i64) -> bool {
        let now = chrono::Utc::now().timestamp();
        let mut map = self.used_nonces.lock().await;
        map.retain(|_, ts| now - *ts < 900);
        if map.contains_key(key) {
            return false;
        }
        map.insert(key.to_string(), now);
        let _ = ttl_secs;
        true
    }
}

pub struct SessionCrypto {
    pub cipher: ChaCha20Poly1305,
    pub send_counter: AtomicU64,
    pub recv_counter: AtomicU64,
}

impl SessionCrypto {
    pub fn new(key: [u8; 32]) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new_from_slice(&key).expect("32-byte key"),
            send_counter: AtomicU64::new(0),
            recv_counter: AtomicU64::new(0),
        }
    }

    fn nonce(counter: u64) -> Nonce {
        let mut n = [0u8; 12];
        n[4..12].copy_from_slice(&counter.to_be_bytes());
        *Nonce::from_slice(&n)
    }

    pub fn seal(&self, plaintext: &[u8]) -> (u64, Vec<u8>) {
        let n = self.send_counter.fetch_add(1, Ordering::SeqCst);
        let ct = self
            .cipher
            .encrypt(&Self::nonce(n), plaintext)
            .expect("chacha encrypt");
        (n, ct)
    }

    pub fn open(&self, n: u64, ciphertext: &[u8]) -> Option<Vec<u8>> {
        let expected = self.recv_counter.load(Ordering::SeqCst);
        if n != expected {
            return None;
        }
        let pt = self.cipher.decrypt(&Self::nonce(n), ciphertext).ok()?;
        self.recv_counter.fetch_add(1, Ordering::SeqCst);
        Some(pt)
    }
}

pub struct DeviceConn {
    pub device_id: String,
    pub key_id: String,
    pub user_id: String,
    pub tx: mpsc::UnboundedSender<String>,
    pub crypto: Arc<SessionCrypto>,
    pub send_lock: Mutex<()>,
    pub connected_at: i64,
    pub lan_ips: Vec<String>,
    pub public_ip: String,
}

impl DeviceConn {
    pub async fn send_json(&self, msg: &serde_json::Value) -> bool {
        let _guard = self.send_lock.lock().await;
        let (n, ct) = self.crypto.seal(msg.to_string().as_bytes());
        let envelope = serde_json::json!({"t": "e", "n": n, "d": crate::util::b64(&ct)});
        self.tx.send(envelope.to_string()).is_ok()
    }
}

pub struct PtyBridge {
    pub device_id: String,
    pub user_id: String,
    pub key_id: String,
    pub tx_browser: mpsc::UnboundedSender<String>,
}

/// X25519 key agreement using the device's static box key and an ephemeral server secret.
pub fn derive_ws_key(
    server_secret: &StaticSecret,
    device_box_pub: &[u8; 32],
    session_id: &str,
) -> [u8; 32] {
    let shared = server_secret.diffie_hellman(&PublicKey::from(*device_box_pub));
    let hk = Hkdf::<Sha256>::new(Some(session_id.as_bytes()), shared.as_bytes());
    let mut okm = [0u8; 32];
    hk.expand(b"agentlink-ws-v1", &mut okm).expect("hkdf");
    okm
}

pub fn gen_server_ephemeral() -> (StaticSecret, [u8; 32]) {
    let mut bytes = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut bytes);
    let secret = StaticSecret::from(bytes);
    let public = PublicKey::from(&secret);
    (secret, *public.as_bytes())
}

pub fn make_app_state(pool: SqlitePool, data_dir: String, port: u16, public_url: String) -> AppState {
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .user_agent("AgentLink/1.0")
        .build()
        .expect("reqwest client");
    AppState {
        pool,
        hub: Arc::new(Hub::new()),
        http,
        data_dir,
        port,
        public_url,
        cookie_secure: std::env::var("AGENTLINK_COOKIE_SECURE").map(|v| v == "1").unwrap_or(false),
    }
}
