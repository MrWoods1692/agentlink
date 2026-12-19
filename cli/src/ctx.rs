use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex, RwLock};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};

use crate::config::Config;

pub struct Ctx {
    pub cfg: RwLock<Config>,
    pub logs_dir: PathBuf,
    pub started_at: i64,
    pub relay: Mutex<RelayRuntime>,
}

#[derive(Default)]
pub struct RelayRuntime {
    pub relay_id: Option<String>,
    pub node_name: Option<String>,
    pub region_country: String,
    pub region_city: String,
    pub scarcity_factor: f64,
    pub stability_factor: f64,
    pub congestion_level: i64,
    pub measured_mbps: f64,
    pub bandwidth_limit_mbps: f64,
    pub last_heartbeat_ok: bool,
    pub last_heartbeat_at: Option<String>,
    pub last_error: Option<String>,
    pub nearest: Value,
    pub total_contribution_today: f64,
    pub monthly_bytes: i64,
    pub country_count: usize,
    pub last_net_bytes: u64,
}

impl Ctx {
    pub fn new(cfg: Config, logs_dir: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            cfg: RwLock::new(cfg),
            logs_dir,
            started_at: chrono::Utc::now().timestamp(),
            relay: Mutex::new(RelayRuntime::default()),
        })
    }
    pub async fn snapshot(&self) -> Config {
        self.cfg.read().await.clone()
    }
}

#[derive(Clone)]
pub struct DeviceLink {
    pub crypto: Arc<WsCrypto>,
    pub tx: mpsc::UnboundedSender<String>,
    pub send_lock: Arc<Mutex<()>>,
}

impl DeviceLink {
    pub async fn send_json(&self, value: &Value) -> bool {
        let _guard = self.send_lock.lock().await;
        let (n, ct) = self.crypto.seal(value.to_string().as_bytes());
        let env = serde_json::json!({"t": "e", "n": n, "d": crate::config::b64e(&ct)});
        self.tx.send(env.to_string()).is_ok()
    }
}

pub struct WsCrypto {
    cipher: ChaCha20Poly1305,
    send_counter: AtomicU64,
    recv_counter: AtomicU64,
}

impl WsCrypto {
    pub fn new(key: [u8; 32]) -> Self {
        Self {
            cipher: ChaCha20Poly1305::new_from_slice(&key).expect("key"),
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
        let ct = self.cipher.encrypt(&Self::nonce(n), plaintext).expect("encrypt");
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
