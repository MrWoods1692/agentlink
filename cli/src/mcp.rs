//! Local stdio MCP server exposing AgentLink Device tools to AI clients.
//!
//! Protocol: JSON-RPC 2.0 over newline-delimited stdin/stdout (MCP stdio transport).
//! Never log to stdout: it is reserved for protocol messages.

use std::io::{self, BufRead, Write};
use std::time::Duration;

use serde_json::{json, Value};

use crate::config::{self, Config};
use crate::crypto::Identity;

pub const SERVER_NAME: &str = "agentlink";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct McpContext {
    pub cfg: Config,
    pub target: String,
    pub base: String,
    pub identity: Identity,
}

impl McpContext {
    pub fn from_args(target: Option<String>, server: Option<String>) -> Result<Self, String> {
        let cfg = config::load_config();
        if cfg.key.is_empty() || cfg.ed25519_secret.is_empty() || cfg.x25519_secret.is_empty() {
            return Err("尚未初始化调用端身份，请先运行 agentlink setup 并绑定调用端 Key".into());
        }
        let target = target
            .filter(|t| !t.trim().is_empty())
            .or_else(|| std::env::var("AGENTLINK_TARGET").ok().filter(|t| !t.trim().is_empty()))
            .ok_or_else(|| "缺少目标设备 Key：请使用 --target <DEVICE_KEY> 或设置 AGENTLINK_TARGET".to_string())?;
        let identity = Identity::from_config(&cfg.ed25519_secret, &cfg.x25519_secret)?;
        let base = server
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| cfg.server_url.clone())
            .trim_end_matches('/')
            .to_string();
        Ok(Self { cfg, target: target.trim().to_string(), base, identity })
    }

    /// Build the signed caller headers required by ACL allow-list devices.
    pub fn signed_headers(&self) -> Vec<(String, String)> {
        let ts = chrono::Utc::now().timestamp().to_string();
        let nonce = config::random_hex(16);
        let sig = self.identity.sign_b64(format!("{}:{}", ts, nonce).as_bytes());
        vec![
            ("X-Agent-Key".into(), self.target.clone()),
            ("X-Caller-Key".into(), self.cfg.key.clone()),
            ("X-Timestamp".into(), ts),
            ("X-Nonce".into(), nonce),
            ("X-Signature".into(), sig),
        ]
    }

    pub fn client(&self, timeout: Duration) -> reqwest::Client {
        reqwest::Client::builder()
            .timeout(timeout)
            .user_agent(format!("AgentLinkMCP/{}", SERVER_VERSION))
            .no_proxy()
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    }

    pub async fn call_exec(&self, args: &Value) -> Result<Value, String> {
        let command = args
            .get("command")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "缺少参数 command".to_string())?;
        if command.len() > 32768 {
            return Err("command 超过 32768 字节上限".into());
        }
        let cwd = args.get("cwd").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
        let timeout_sec = args
            .get("timeout_sec")
            .and_then(|v| v.as_i64())
            .unwrap_or(60)
            .clamp(1, 3600);
        let body = json!({
            "key": self.target,
            "command": command,
            "cwd": cwd,
            "timeout_sec": timeout_sec,
        });
        let client = self.client(Duration::from_secs((timeout_sec + 20) as u64));
        let mut req = client.post(format!("{}/api/v1/agent/exec", self.base));
        for (k, v) in self.signed_headers() {
            req = req.header(k, v);
        }
        let resp = req.json(&body).send().await.map_err(|e| format!("请求控制面失败: {}", e))?;
        let status = resp.status();
        let v: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        if !status.is_success() {
            let err = api_error_message(status.as_u16(), &v);
            return Err(err);
        }
        Ok(v)
    }

    pub async fn call_status(&self) -> Result<Value, String> {
        let client = self.client(Duration::from_secs(30));
        let mut req = client.get(format!("{}/api/v1/agent/status", self.base));
        for (k, v) in self.signed_headers() {
            req = req.header(k, v);
        }
        let resp = req.send().await.map_err(|e| format!("请求控制面失败: {}", e))?;
        let status = resp.status();
        let v: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        if !status.is_success() {
            return Err(api_error_message(status.as_u16(), &v));
        }
        Ok(v)
    }

    pub async fn call_terminals(&self) -> Result<Value, String> {
        let client = self.client(Duration::from_secs(30));
        let mut req = client.get(format!("{}/api/v1/agent/terminals", self.base));
        for (k, v) in self.signed_headers() {
            req = req.header(k, v);
        }
        let resp = req.send().await.map_err(|e| format!("请求控制面失败: {}", e))?;
        let status = resp.status();
        let v: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        if !status.is_success() {
            return Err(api_error_message(status.as_u16(), &v));
        }
        Ok(v)
    }
}

fn api_error_message(status: u16, body: &Value) -> String {
    let code = body.get("error").and_then(|v| v.as_str()).unwrap_or("ERROR");
    let message = body.get("message").and_then(|v| v.as_str()).unwrap_or("请求失败");
    let mut out = format!("HTTP {} {}: {}", status, code, message);
    match code {
        "ACL_CLIENT_REQUIRED" => out.push_str("（目标设备已开启白名单；请在本机运行 agentlink setup 配置调用端 Key 后使用 agentlink mcp）"),
        "ACL_KEY_DENIED" => out.push_str("（调用端 Key 不在目标设备允许列表，或签名校验失败）"),
        "ACL_SIGNATURE_EXPIRED" => out.push_str("（请检查本机时间同步）"),
        "DEVICE_OFFLINE" => out.push_str("（目标设备当前离线）"),
        "INVALID_KEY" => out.push_str("（请检查目标设备 Key 是否有效）"),
        "ACCOUNT_BANNED" => {
            if let Some(email) = body.get("admin_email").and_then(|v| v.as_str()) {
                out.push_str(&format!("（请联系管理员 {}）", email));
            }
        }
        _ => {}
    }
    out
}

fn tools_list() -> Value {
    json!([
        {
            "name": "agentlink_exec",
            "description": "在已绑定的远程设备上执行一条非交互式 Shell 命令。返回 exit_code、stdout、stderr、duration_ms、route。修改系统、删除数据或关机等高风险操作前先向用户确认。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "要在目标设备上执行的 Shell 命令"},
                    "cwd": {"type": "string", "description": "可选的工作目录"},
                    "timeout_sec": {"type": "integer", "description": "超时秒数，默认 60，范围 1-3600", "minimum": 1, "maximum": 3600}
                },
                "required": ["command"],
                "additionalProperties": false
            }
        },
        {
            "name": "agentlink_status",
            "description": "查询目标设备是否在线、主机信息、访问控制（ACL）模式与最近一次心跳。",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        },
        {
            "name": "agentlink_terminals",
            "description": "列出目标设备当前可用的交互式终端（Shell）及默认终端。",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
        }
    ])
}

fn text_result(text: String, is_error: bool) -> Value {
    json!({
        "content": [{"type": "text", "text": text}],
        "isError": is_error
    })
}

async fn call_tool(ctx: &McpContext, params: &Value) -> Value {
    let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let empty = json!({});
    let args = params.get("arguments").unwrap_or(&empty);
    let outcome: Result<Value, String> = match name {
        "agentlink_exec" => match ctx.call_exec(args).await {
            Ok(v) => {
                let exit_code = v.get("exit_code").and_then(|x| x.as_i64()).unwrap_or(-1);
                let is_error = exit_code != 0;
                let payload = json!({
                    "ok": !is_error,
                    "exit_code": exit_code,
                    "stdout": v.get("stdout").and_then(|x| x.as_str()).unwrap_or(""),
                    "stderr": v.get("stderr").and_then(|x| x.as_str()).unwrap_or(""),
                    "duration_ms": v.get("duration_ms").and_then(|x| x.as_i64()).unwrap_or(0),
                    "route": v.get("route").and_then(|x| x.as_str()).unwrap_or(""),
                    "request_id": v.get("request_id").and_then(|x| x.as_str()).unwrap_or(""),
                });
                return text_result(serde_json::to_string_pretty(&payload).unwrap_or_default(), is_error);
            }
            Err(e) => Err(e),
        },
        "agentlink_status" => ctx.call_status().await,
        "agentlink_terminals" => ctx.call_terminals().await,
        _ => return text_result(format!("未知工具: {}", name), true),
    };
    match outcome {
        Ok(v) => text_result(serde_json::to_string_pretty(&v).unwrap_or_default(), false),
        Err(e) => text_result(e, true),
    }
}

/// Handle one JSON-RPC message. Returns None for notifications and requests that need no reply.
async fn handle_message(ctx: &McpContext, msg: &Value) -> Option<Value> {
    let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let id = msg.get("id").cloned();
    // Requests always carry an id; notifications never get a response.
    let id = id?;
    let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
    let result = match method {
        "initialize" => {
            let protocol = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("2024-11-05");
            json!({
                "protocolVersion": protocol,
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": SERVER_NAME, "version": SERVER_VERSION},
                "instructions": "使用 agentlink_exec 在已授权设备上执行 Shell 命令，先用 agentlink_status 确认在线状态。修改系统、删除数据或关机等高风险操作前必须先征得用户确认。"
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools_list()}),
        "tools/call" => call_tool(ctx, &params).await,
        other => {
            return Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": format!("Method not found: {}", other)}
            }));
        }
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

pub async fn run(target: Option<String>, server: Option<String>) -> Result<(), String> {
    let ctx = McpContext::from_args(target, server)?;
    eprintln!(
        "[agentlink mcp] ready · server={} · target={}",
        ctx.base,
        config::mask_key(&ctx.target)
    );
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let resp = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": format!("Parse error: {}", e)}});
                let _ = writeln!(out, "{}", resp);
                let _ = out.flush();
                continue;
            }
        };
        if let Some(resp) = handle_message(&ctx, &msg).await {
            if writeln!(out, "{}", resp).is_err() {
                break;
            }
            let _ = out.flush();
        }
    }
    Ok(())
}
