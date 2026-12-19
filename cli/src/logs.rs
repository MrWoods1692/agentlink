use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub fn append(logs_dir: &Path, category: &str, max_mb: u64, value: Value) {
    let _ = fs::create_dir_all(logs_dir);
    let category = match category {
        "shell" | "acl" | "relay" | "system" => category,
        _ => "system",
    };
    let path = logs_dir.join(format!("{}.log", category));
    let max_bytes = max_mb.max(1) * 1024 * 1024;
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() >= max_bytes {
            let rotated = logs_dir.join(format!("{}.log.1", category));
            let _ = fs::remove_file(&rotated);
            let _ = fs::rename(&path, &rotated);
        }
    }
    let mut entry = value;
    if entry.get("ts").is_none() {
        entry["ts"] = json!(now());
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{}", entry);
    }
}

pub fn shell(logs_dir: &Path, max_mb: u64, value: Value) {
    append(logs_dir, "shell", max_mb, value);
}
pub fn acl(logs_dir: &Path, max_mb: u64, value: Value) {
    append(logs_dir, "acl", max_mb, value);
}
pub fn relay(logs_dir: &Path, max_mb: u64, value: Value) {
    append(logs_dir, "relay", max_mb, value);
}
pub fn system(logs_dir: &Path, max_mb: u64, value: Value) {
    append(logs_dir, "system", max_mb, value);
}

pub fn read_logs(
    logs_dir: &Path,
    category: &str,
    query: &str,
    limit: usize,
    offset: usize,
) -> (usize, Vec<Value>) {
    let category = match category {
        "shell" | "acl" | "relay" | "system" => category,
        _ => "system",
    };
    let path = logs_dir.join(format!("{}.log", category));
    let content = fs::read_to_string(&path).unwrap_or_default();
    let q = query.trim().to_ascii_lowercase();
    let mut matched: Vec<Value> = Vec::new();
    for line in content.lines().rev() {
        if line.trim().is_empty() {
            continue;
        }
        if !q.is_empty() && !line.to_ascii_lowercase().contains(&q) {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(v) => matched.push(v),
            Err(_) => matched.push(json!({"ts": "", "raw": line})),
        }
    }
    let total = matched.len();
    let page = matched.into_iter().skip(offset).take(limit).collect();
    (total, page)
}

pub fn read_all_lines(logs_dir: &Path, category: &str) -> Vec<String> {
    let path = logs_dir.join(format!("{}.log", category));
    fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .map(|s| s.to_string())
        .collect()
}

pub fn prune_old(logs_dir: &Path, retention_days: i64) {
    let cutoff = std::time::SystemTime::now()
        - std::time::Duration::from_secs((retention_days.max(1) as u64) * 86400);
    if let Ok(entries) = fs::read_dir(logs_dir) {
        for e in entries.flatten() {
            if let Ok(meta) = e.metadata() {
                if let Ok(modified) = meta.modified() {
                    if modified < cutoff {
                        let _ = fs::remove_file(e.path());
                    }
                }
            }
        }
    }
}

pub fn log_file_path(logs_dir: &Path, category: &str) -> PathBuf {
    let category = match category {
        "shell" | "acl" | "relay" | "system" => category,
        _ => "system",
    };
    logs_dir.join(format!("{}.log", category))
}

/// Build a diagnostics bundle with key material and proxy credentials redacted.
pub fn diagnostics(
    cfg: &crate::config::Config,
    logs_dir: &Path,
) -> Value {
    let mut config_json = serde_json::to_value(cfg).unwrap_or(json!({}));
    if let Some(o) = config_json.as_object_mut() {
        o.insert("key".into(), json!(crate::config::mask_key(&cfg.key)));
        o.insert("ed25519_secret".into(), json!("<redacted>"));
        o.insert("x25519_secret".into(), json!("<redacted>"));
        o.insert("local_panel_token".into(), json!("<redacted>"));
        o.insert("proxy_url".into(), json!(redact_url(&cfg.proxy_url)));
    }
    let mut logs = serde_json::Map::new();
    for cat in ["system", "shell", "acl", "relay"] {
        let (_, entries) = read_logs(logs_dir, cat, "", 200, 0);
        logs.insert(cat.to_string(), json!(entries));
    }
    json!({
        "generated_at": now(),
        "app_version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "config": config_json,
        "logs": Value::Object(logs),
    })
}

pub fn redact_url(url: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    let mut s = url.to_string();
    if let Some(idx) = s.find("://") {
        let after = &s[idx + 3..];
        if let Some(at) = after.find('@') {
            s = format!("{}://***@{}", &s[..idx], &after[at + 1..]);
        }
    }
    s
}
