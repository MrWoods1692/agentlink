use serde_json::Value;

use crate::config::Config;

pub fn validate_endpoint(cfg: &Config) -> Result<(), String> {
    if cfg.custom_public_host.trim().is_empty() || cfg.custom_public_port == 0 {
        return Err("请先配置公网地址与端口映射，并完成服务端可达性验证".into());
    }
    Ok(())
}

pub async fn verify_endpoint(cfg: &mut Config) -> Result<String, String> {
    validate_endpoint(cfg)?;
    let response = crate::proc::build_http_client(cfg)
        .post(format!("{}/api/v1/devices/public-endpoint", crate::config::server_http_base(cfg)))
        .header("X-Agent-Key", &cfg.key)
        .json(&serde_json::json!({
            "host": cfg.custom_public_host,
            "external_port": cfg.custom_public_port,
            "local_port": cfg.custom_local_port,
            "proto": cfg.custom_proto,
        }))
        .send()
        .await
        .map_err(|e| format!("无法连接控制面进行公网探测: {}", e))?;
    let status = response.status();
    let body: Value = response.json().await.unwrap_or(serde_json::json!({}));
    if !status.is_success() {
        return Err(body.get("message").and_then(Value::as_str).unwrap_or("公网探测请求失败").to_string());
    }
    cfg.public_endpoint_verified = body.get("verified").and_then(Value::as_bool).unwrap_or(false);
    crate::config::save_config(cfg)?;
    if !cfg.public_endpoint_verified {
        return Err(body.get("message").and_then(Value::as_str).unwrap_or("公网入口尚不可达，中继贡献未开启").to_string());
    }
    Ok("公网入口已通过服务端入站探测".into())
}

pub async fn enable_relay(cfg: &mut Config) -> Result<String, String> {
    verify_endpoint(cfg).await?;
    cfg.relay_enabled = true;
    crate::config::save_config(cfg)?;
    Ok("公网入口验证通过，中继贡献已开启".into())
}
