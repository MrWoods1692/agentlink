//! Same-account target discovery for the CLI and MCP server.
//!
//! Every installed client signs requests with its own bound device identity.
//! The control plane lists all devices of the same account and tells us which
//! ones permit this caller (allow_all or an ACL allow-list entry containing our
//! key). This lets a freshly installed CLI operate other permitted machines of
//! the same account without copy-pasting their Device Keys.

use serde_json::{json, Value};
use std::time::Duration;

use crate::config::{self, Config};
use crate::crypto::Identity;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetRef {
    /// Legacy explicit plain Device Key (`al_live_...`).
    PlainKey(String),
    /// Same-account device identified by its server-side key record id.
    KeyId { key_id: String, label: String },
}

impl TargetRef {
    pub fn display_name(&self) -> String {
        match self {
            TargetRef::PlainKey(k) => config::mask_key(k),
            TargetRef::KeyId { key_id, label } => {
                if label.is_empty() {
                    key_id.clone()
                } else {
                    format!("{} ({})", label, key_id)
                }
            }
        }
    }

    pub fn masked(&self) -> String {
        match self {
            TargetRef::PlainKey(k) => config::mask_key(k),
            TargetRef::KeyId { key_id, .. } => key_id.clone(),
        }
    }
}

/// Signed caller headers required by all caller-scoped endpoints.
pub fn signed_headers(cfg: &Config, identity: &Identity) -> Vec<(String, String)> {
    let ts = chrono::Utc::now().timestamp().to_string();
    let nonce = config::random_hex(16);
    let sig = identity.sign_b64(format!("{}:{}", ts, nonce).as_bytes());
    vec![
        ("X-Caller-Key".into(), cfg.key.clone()),
        ("X-Timestamp".into(), ts),
        ("X-Nonce".into(), nonce),
        ("X-Signature".into(), sig),
    ]
}

pub async fn fetch_devices(cfg: &Config, identity: &Identity) -> Result<Value, String> {
    let client = crate::proc::build_http_client(cfg);
    let base = config::server_http_base(cfg);
    let mut req = client
        .get(format!("{}/api/v1/caller/devices", base))
        .timeout(Duration::from_secs(15));
    for (k, v) in signed_headers(cfg, identity) {
        req = req.header(k, v);
    }
    let resp = req.send().await.map_err(|e| format!("获取同账号设备列表失败: {}", e))?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(json!({}));
    if !status.is_success() {
        return Err(crate::commands::print_api_error(status.as_u16(), &body));
    }
    Ok(body)
}

fn device_label(v: &Value) -> String {
    let name = v.get("name").and_then(Value::as_str).unwrap_or("").trim();
    let host = v.get("hostname").and_then(Value::as_str).unwrap_or("").trim();
    let remark = v.get("remark").and_then(Value::as_str).unwrap_or("").trim();
    let key_id = v.get("key_id").and_then(Value::as_str).unwrap_or("");
    let label = if !name.is_empty() {
        name.to_string()
    } else if !remark.is_empty() {
        remark.to_string()
    } else if !host.is_empty() {
        host.to_string()
    } else {
        key_id.to_string()
    };
    label
}

fn describe_devices(devices: &[Value]) -> String {
    devices
        .iter()
        .map(|d| {
            let label = device_label(d);
            let key_id = d.get("key_id").and_then(Value::as_str).unwrap_or("");
            let host = d.get("hostname").and_then(Value::as_str).unwrap_or("");
            if !host.is_empty() && host != label {
                format!("{} / {} ({})", label, host, key_id)
            } else {
                format!("{} ({})", label, key_id)
            }
        })
        .collect::<Vec<_>>()
        .join("、")
}

/// Match a human-friendly selector against same-account device rows.
/// Precedence: exact key_id -> exact device_id -> exact hostname -> exact remark -> unique prefix.
pub fn match_device<'a>(devices: &'a [Value], selector: &str) -> Result<&'a Value, String> {
    let sel = selector.trim();
    if sel.is_empty() {
        return Err("目标设备不能为空".into());
    }
    if devices.is_empty() {
        return Err("当前账号下还没有已绑定的设备，请先在目标机器上运行 agentlink setup".into());
    }
    let sel_lower = sel.to_lowercase();
    let pick = |pred: &dyn Fn(&Value) -> bool| -> Vec<&Value> {
        devices.iter().filter(|d| pred(d)).collect()
    };
    let field = |d: &Value, key: &str| -> String {
        d.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string()
    };
    let by_key = pick(&|d| field(d, "key_id") == sel);
    let by_device = pick(&|d| field(d, "device_id") == sel);
    let by_host = pick(&|d| {
        let h = field(d, "hostname");
        !h.is_empty() && h.to_lowercase() == sel_lower
    });
    let by_remark = pick(&|d| {
        let r = field(d, "remark");
        !r.is_empty() && r.to_lowercase() == sel_lower
    });
    let chosen = if !by_key.is_empty() {
        by_key
    } else if !by_device.is_empty() {
        by_device
    } else if !by_host.is_empty() {
        by_host
    } else if !by_remark.is_empty() {
        by_remark
    } else {
        pick(&|d| {
            let key_id = field(d, "key_id").to_lowercase();
            let device_id = field(d, "device_id").to_lowercase();
            let hostname = field(d, "hostname").to_lowercase();
            let remark = field(d, "remark").to_lowercase();
            let name = field(d, "name").to_lowercase();
            key_id.starts_with(&sel_lower)
                || device_id.starts_with(&sel_lower)
                || (!hostname.is_empty() && hostname.starts_with(&sel_lower))
                || (!remark.is_empty() && remark.starts_with(&sel_lower))
                || (!name.is_empty() && name.starts_with(&sel_lower))
        })
    };
    match chosen.len() {
        1 => Ok(chosen[0]),
        0 => Err(format!(
            "同账号下未找到匹配「{}」的设备；可用设备：{}",
            sel,
            describe_devices(devices)
        )),
        _ => Err(format!(
            "「{}」匹配到多台设备：{}；请使用完整的 key_id 指定 --target",
            sel,
            describe_devices(
                &chosen.into_iter().cloned().collect::<Vec<Value>>()
            )
        )),
    }
}

fn device_allowed(d: &Value) -> bool {
    d.get("allowed").and_then(Value::as_bool).unwrap_or(false)
}

fn device_online(d: &Value) -> bool {
    d.get("online").and_then(Value::as_bool).unwrap_or(false)
}

fn device_is_self(d: &Value) -> bool {
    d.get("is_self").and_then(Value::as_bool).unwrap_or(false)
}

/// Resolve an optional selector into a concrete target. When no selector is
/// given (neither argument nor AGENTLINK_TARGET), a single online permitted
/// remote machine is selected automatically; otherwise an actionable error lists candidates.
pub async fn resolve_target(
    cfg: &Config,
    identity: &Identity,
    selector: Option<&str>,
) -> Result<TargetRef, String> {
    let sel = selector
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            std::env::var("AGENTLINK_TARGET")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        });
    if let Some(sel) = sel {
        if sel.starts_with("al_live_") {
            return Ok(TargetRef::PlainKey(sel));
        }
        let data = fetch_devices(cfg, identity).await?;
        let devices = data
            .get("devices")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let chosen = match_device(&devices, &sel)?;
        let key_id = chosen
            .get("key_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if !device_allowed(chosen) {
            return Err(format!(
                "目标设备「{}」({}) 未允许当前设备调用：请在控制台把本机 Key 加入该设备的 ACL 白名单，或将该设备设为允许全部调用端",
                device_label(chosen),
                key_id
            ));
        }
        return Ok(TargetRef::KeyId {
            key_id,
            label: device_label(chosen),
        });
    }

    let data = fetch_devices(cfg, identity).await?;
    let devices = data
        .get("devices")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let remote_allowed: Vec<&Value> = devices
        .iter()
        .filter(|d| !device_is_self(d) && device_allowed(d))
        .collect();
    let online: Vec<&Value> = remote_allowed.iter().copied().filter(|d| device_online(d)).collect();
    if online.len() == 1 {
        let chosen = online[0];
        return Ok(TargetRef::KeyId {
            key_id: chosen.get("key_id").and_then(Value::as_str).unwrap_or("").to_string(),
            label: device_label(chosen),
        });
    }
    if online.len() > 1 {
        let owned: Vec<Value> = online.into_iter().cloned().collect();
        return Err(format!(
            "同账号下有多台在线且允许当前设备操作的机器，请使用 --target 指定：{}",
            describe_devices(&owned)
        ));
    }
    if remote_allowed.is_empty() {
        let all_remote: Vec<&Value> = devices.iter().filter(|d| !device_is_self(d)).collect();
        if all_remote.is_empty() {
            return Err("当前账号下还没有其他已绑定的设备；请先在目标机器上运行 agentlink setup".into());
        }
        let owned: Vec<Value> = all_remote.into_iter().cloned().collect();
        return Err(format!(
            "同账号下没有允许当前设备操作的机器；请在控制台为以下设备的 ACL 添加本机 Key（或设为允许全部）：{}",
            describe_devices(&owned)
        ));
    }
    let owned: Vec<Value> = remote_allowed.into_iter().cloned().collect();
    Err(format!(
        "同账号下允许当前设备操作的机器当前离线：{}。请先启动目标机器上的 AgentLink 守护进程",
        describe_devices(&owned)
    ))
}

pub async fn exec_target(
    cfg: &Config,
    identity: &Identity,
    target: &TargetRef,
    command: &str,
    cwd: Option<&str>,
    timeout_sec: i64,
) -> Result<(u16, Value), String> {
    let client = crate::proc::build_http_client(cfg);
    let base = config::server_http_base(cfg);
    let timeout_sec = timeout_sec.clamp(1, 3600);
    let mut body = json!({
        "command": command,
        "cwd": cwd,
        "timeout_sec": timeout_sec,
    });
    let mut req = client
        .post(format!("{}/api/v1/agent/exec", base))
        .timeout(Duration::from_secs((timeout_sec + 20) as u64));
    for (k, v) in signed_headers(cfg, identity) {
        req = req.header(k, v);
    }
    match target {
        TargetRef::PlainKey(key) => {
            body["key"] = json!(key);
            req = req.header("X-Agent-Key", key);
        }
        TargetRef::KeyId { key_id, .. } => {
            body["target_key_id"] = json!(key_id);
        }
    }
    let resp = req
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("请求控制面失败: {}", e))?;
    let status = resp.status().as_u16();
    let value: Value = resp.json().await.unwrap_or(json!({}));
    Ok((status, value))
}

pub async fn status_target(cfg: &Config, identity: &Identity, target: &TargetRef) -> Result<Value, String> {
    let client = crate::proc::build_http_client(cfg);
    let base = config::server_http_base(cfg);
    let mut req = match target {
        TargetRef::PlainKey(key) => client
            .get(format!("{}/api/v1/agent/status", base))
            .header("X-Agent-Key", key),
        TargetRef::KeyId { key_id, .. } => client.get(format!(
            "{}/api/v1/agent/status?key_id={}",
            base,
            urlencoding::encode(key_id)
        )),
    };
    req = req.timeout(Duration::from_secs(15));
    for (k, v) in signed_headers(cfg, identity) {
        req = req.header(k, v);
    }
    let resp = req.send().await.map_err(|e| format!("查询设备状态失败: {}", e))?;
    let status = resp.status();
    let value: Value = resp.json().await.unwrap_or(json!({}));
    if !status.is_success() {
        return Err(crate::commands::print_api_error(status.as_u16(), &value));
    }
    Ok(value)
}

pub async fn terminals_target(cfg: &Config, identity: &Identity, target: &TargetRef) -> Result<Value, String> {
    let client = crate::proc::build_http_client(cfg);
    let base = config::server_http_base(cfg);
    let mut req = match target {
        TargetRef::PlainKey(key) => client
            .get(format!("{}/api/v1/agent/terminals", base))
            .header("X-Agent-Key", key),
        TargetRef::KeyId { key_id, .. } => client.get(format!(
            "{}/api/v1/agent/terminals?key_id={}",
            base,
            urlencoding::encode(key_id)
        )),
    };
    req = req.timeout(Duration::from_secs(30));
    for (k, v) in signed_headers(cfg, identity) {
        req = req.header(k, v);
    }
    let resp = req.send().await.map_err(|e| format!("查询终端列表失败: {}", e))?;
    let status = resp.status();
    let value: Value = resp.json().await.unwrap_or(json!({}));
    if !status.is_success() {
        return Err(crate::commands::print_api_error(status.as_u16(), &value));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::match_device;
    use serde_json::json;

    fn sample() -> Vec<serde_json::Value> {
        vec![
            json!({"key_id": "key_aaa111", "device_id": "dev_111", "hostname": "build-node", "remark": "构建机", "name": "构建机", "allowed": true, "online": true, "is_self": false}),
            json!({"key_id": "key_bbb222", "device_id": "dev_222", "hostname": "home-pc", "remark": "家里电脑", "name": "家里电脑", "allowed": false, "online": false, "is_self": false}),
            json!({"key_id": "key_ccc333", "device_id": "dev_333", "hostname": "office-pc", "remark": "办公机", "name": "办公机", "allowed": true, "online": false, "is_self": false}),
        ]
    }

    #[test]
    fn matches_exact_and_prefix_selectors() {
        let devices = sample();
        assert_eq!(match_device(&devices, "key_aaa111").unwrap()["hostname"], "build-node");
        assert_eq!(match_device(&devices, "dev_222").unwrap()["hostname"], "home-pc");
        assert_eq!(match_device(&devices, "构建机").unwrap()["key_id"], "key_aaa111");
        assert_eq!(match_device(&devices, "HOME-PC").unwrap()["key_id"], "key_bbb222");
        assert_eq!(match_device(&devices, "office").unwrap()["key_id"], "key_ccc333");
    }

    #[test]
    fn reports_missing_and_ambiguous_selectors() {
        let devices = sample();
        let missing = match_device(&devices, "nope").unwrap_err();
        assert!(missing.contains("未找到"), "{}", missing);
        let mut with_dup = sample();
        with_dup.push(json!({"key_id": "key_ddd444", "device_id": "dev_444", "hostname": "home-pc", "remark": "", "name": "home-pc"}));
        let ambiguous = match_device(&with_dup, "home-pc").unwrap_err();
        assert!(ambiguous.contains("多台设备"), "{}", ambiguous);
        let prefix = match_device(&with_dup, "home").unwrap_err();
        assert!(prefix.contains("多台设备"), "{}", prefix);
    }
}
