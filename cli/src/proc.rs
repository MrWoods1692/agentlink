use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::net::UdpSocket;
use std::time::Duration;
use sysinfo::{Disks, System};

use crate::config::Config;
use crate::crypto::Identity;

pub fn hostname() -> String {
    hostname::get()
        .ok()
        .and_then(|h| h.into_string().ok())
        .unwrap_or_else(|| "unknown-host".to_string())
}

pub fn machine_fingerprint() -> String {
    let mut h = Sha256::new();
    h.update(hostname().as_bytes());
    h.update(std::env::consts::OS.as_bytes());
    h.update(std::env::consts::ARCH.as_bytes());
    for p in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
        if let Ok(s) = std::fs::read_to_string(p) {
            h.update(s.trim().as_bytes());
        }
    }
    if let Ok(user) = std::env::var("USERNAME").or_else(|_| std::env::var("USER")) {
        h.update(user.as_bytes());
    }
    if let Ok(machine) = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")) {
        h.update(machine.as_bytes());
    }
    hex::encode(h.finalize())
}

pub fn local_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

pub fn detect_nat_type() -> String {
    let ip = local_ip();
    if ip.starts_with("10.") || ip.starts_with("192.168.") || is_private_172(&ip) {
        "nat".to_string()
    } else if ip == "127.0.0.1" {
        "loopback".to_string()
    } else {
        "public".to_string()
    }
}

fn is_private_172(ip: &str) -> bool {
    if let Some(rest) = ip.strip_prefix("172.") {
        if let Some(second) = rest.split('.').next().and_then(|s| s.parse::<u8>().ok()) {
            return (16..=31).contains(&second);
        }
    }
    false
}

pub fn detect_device_type() -> String {
    if let Ok(v) = std::env::var("AGENTLINK_DEVICE_TYPE") {
        if !v.trim().is_empty() {
            return v.trim().to_string();
        }
    }
    if std::path::Path::new("/sys/class/power_supply/BAT0").exists()
        || std::path::Path::new("/sys/class/power_supply/BAT1").exists()
    {
        return "laptop".to_string();
    }
    if std::path::Path::new("/.dockerenv").exists() {
        return "container".to_string();
    }
    if let Ok(model) = std::fs::read_to_string("/sys/class/dmi/id/product_name") {
        let m = model.to_lowercase();
        if m.contains("virtual") || m.contains("vmware") || m.contains("kvm") || m.contains("qemu") {
            return "vm".to_string();
        }
        if m.contains("server") || m.contains("poweredge") || m.contains("proliant") {
            return "server".to_string();
        }
    }
    if cfg!(target_os = "linux") && std::path::Path::new("/sys/class/dmi/id/product_name").exists() {
        return "server".to_string();
    }
    "desktop".to_string()
}

pub fn os_info() -> String {
    let name = System::name().unwrap_or_else(|| std::env::consts::OS.to_string());
    let version = System::os_version().unwrap_or_default();
    let kernel = System::kernel_version().unwrap_or_default();
    format!("{} {} (kernel {})", name, version, kernel).trim().to_string()
}

pub fn hw_spec(sys: &System) -> Value {
    let disks = Disks::new_with_refreshed_list();
    let disk_list: Vec<Value> = disks
        .list()
        .iter()
        .map(|d| {
            json!({
                "name": d.name().to_string_lossy(),
                "mount": d.mount_point().to_string_lossy(),
                "fs": d.file_system().to_string_lossy(),
                "total_gb": round2(d.total_space() as f64 / 1e9),
            })
        })
        .collect();
    let cpu = sys.cpus().first();
    json!({
        "hostname": hostname(),
        "device_type": detect_device_type(),
        "os_info": os_info(),
        "arch": std::env::consts::ARCH,
        "cpu_model": cpu.map(|c| c.brand().to_string()).unwrap_or_default(),
        "cpu_cores": sys.cpus().len(),
        "cpu_freq_mhz": cpu.map(|c| c.frequency()).unwrap_or(0),
        "mem_total_gb": round2(sys.total_memory() as f64 / 1e9),
        "gpu": std::env::var("AGENTLINK_GPU_NAME").ok(),
        "disks": disk_list,
        "nat_type": detect_nat_type(),
        "lan_ip": local_ip(),
    })
}

pub fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn collect_metrics(sys: &mut System, disks: &mut Disks) -> Value {
    sys.refresh_cpu_usage();
    sys.refresh_memory();
    disks.refresh(true);
    let cores: Vec<f64> = sys.cpus().iter().map(|c| round2(c.cpu_usage() as f64)).collect();
    let mem_total = sys.total_memory();
    let mem_used = sys.used_memory();
    let swap_total = sys.total_swap();
    let swap_used = sys.used_swap();
    let disk_list: Vec<Value> = disks
        .list()
        .iter()
        .map(|d| {
            let total = d.total_space();
            let avail = d.available_space();
            let used = total.saturating_sub(avail);
            json!({
                "mount": d.mount_point().to_string_lossy(),
                "name": d.name().to_string_lossy(),
                "total_gb": round2(total as f64 / 1e9),
                "used_gb": round2(used as f64 / 1e9),
                "percent": if total > 0 { round2(used as f64 / total as f64 * 100.0) } else { 0.0 },
            })
        })
        .collect();
    let uptime = System::uptime();
    json!({
        "cpu_percent": round2(sys.global_cpu_usage() as f64),
        "cpu_cores": cores,
        "mem_total_gb": round2(mem_total as f64 / 1e9),
        "mem_used_gb": round2(mem_used as f64 / 1e9),
        "mem_percent": if mem_total > 0 { round2(mem_used as f64 / mem_total as f64 * 100.0) } else { 0.0 },
        "swap_total_gb": round2(swap_total as f64 / 1e9),
        "swap_used_gb": round2(swap_used as f64 / 1e9),
        "swap_percent": if swap_total > 0 { round2(swap_used as f64 / swap_total as f64 * 100.0) } else { 0.0 },
        "disks": disk_list,
        "gpu": null,
        "net_up_mbps": 0.0,
        "net_down_mbps": 0.0,
        "uptime_sec": uptime,
        "collected_at": chrono::Utc::now().to_rfc3339(),
    })
}

pub fn build_http_client(cfg: &Config) -> reqwest::Client {
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(format!("AgentLinkCLI/{}", env!("CARGO_PKG_VERSION")));
    let bypass = "localhost,127.0.0.1,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16";
    let mode = cfg.net_mode.as_str();
    if mode == "direct" {
        builder = builder.no_proxy();
    } else if mode == "proxy" && !cfg.proxy_url.trim().is_empty() {
        let mut url = cfg.proxy_url.trim().to_string();
        if !url.contains("://") {
            url = format!("http://{}", url);
        }
        if let Ok(proxy) = reqwest::Proxy::all(&url) {
            let proxy = proxy.no_proxy(reqwest::NoProxy::from_string(bypass));
            builder = builder.proxy(proxy);
        }
    } else if mode == "custom" {
        if !cfg.bind_interface.trim().is_empty() {
            if let Ok(ip) = cfg.bind_interface.trim().parse::<std::net::IpAddr>() {
                builder = builder.local_address(ip);
            }
        }
        builder = builder.no_proxy();
    }
    // "system" mode keeps reqwest default behaviour (reads HTTP_PROXY / HTTPS_PROXY / ALL_PROXY / NO_PROXY)
    builder.build().unwrap_or_else(|_| reqwest::Client::new())
}

pub fn device_payload(cfg: &Config, id: &Identity) -> Value {
    let mut sys = System::new_all();
    sys.refresh_all();
    let spec = hw_spec(&sys);
    let host = hostname();
    json!({
        "key": cfg.key,
        "machine_fingerprint": machine_fingerprint(),
        "device_pubkey": id.verify_b64(),
        "box_pubkey": id.box_pub_b64(),
        "hostname": host,
        "device_type": detect_device_type(),
        "os_info": os_info(),
        "hw_spec": spec,
        "nat_type": detect_nat_type(),
        "lan_ips": [local_ip()],
        "public_ip": "",
        "local_listen_port": cfg.relay_port,
    })
}
