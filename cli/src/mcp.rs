//! Local stdio MCP server exposing AgentLink Device tools to AI clients.
//!
//! Protocol: JSON-RPC 2.0 over newline-delimited stdin/stdout (MCP stdio transport).
//! Never log to stdout: it is reserved for protocol messages.

use std::io::{self, BufRead, Write};

use serde_json::{json, Value};

use crate::config::{self, Config};
use crate::crypto::Identity;
use crate::targets::{self, TargetRef};

pub const SERVER_NAME: &str = "agentlink";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct McpContext {
    pub cfg: Config,
    pub default_target: Option<String>,
    pub identity: Identity,
}

impl McpContext {
    pub fn from_args(target: Option<String>, server: Option<String>) -> Result<Self, String> {
        let mut cfg = config::load_config();
        if cfg.key.is_empty() || cfg.ed25519_secret.is_empty() || cfg.x25519_secret.is_empty() {
            return Err("尚未初始化调用端身份，请先运行 agentlink setup 并绑定调用端 Key".into());
        }
        if let Some(server) = server.filter(|s| !s.trim().is_empty()) {
            cfg.server_url = server.trim_end_matches('/').to_string();
        }
        let default_target = target
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .or_else(|| std::env::var("AGENTLINK_TARGET").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
        let identity = Identity::from_config(&cfg.ed25519_secret, &cfg.x25519_secret)?;
        Ok(Self { cfg, default_target, identity })
    }

    async fn resolve_target(&self, explicit: Option<&str>) -> Result<TargetRef, String> {
        let selector = explicit
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .or_else(|| self.default_target.clone());
        targets::resolve_target(&self.cfg, &self.identity, selector.as_deref()).await
    }

    pub async fn call_exec(&self, target: &TargetRef, args: &Value) -> Result<Value, String> {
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
        let (status, v) = targets::exec_target(&self.cfg, &self.identity, target, command, cwd, timeout_sec).await?;
        if !(200..300).contains(&status) {
            return Err(api_error_message(status, &v));
        }
        Ok(v)
    }

    pub async fn call_status(&self, target: &TargetRef) -> Result<Value, String> {
        targets::status_target(&self.cfg, &self.identity, target).await
    }

    pub async fn call_terminals(&self, target: &TargetRef) -> Result<Value, String> {
        targets::terminals_target(&self.cfg, &self.identity, target).await
    }

    pub async fn call_devices(&self) -> Result<Value, String> {
        targets::fetch_devices(&self.cfg, &self.identity).await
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
        "TARGET_NOT_FOUND" => out.push_str("（请使用 agentlink_devices 查看同账号可用设备）"),
        "TARGET_AMBIGUOUS" => out.push_str("（请使用完整 key_id 作为 target）"),
        "ACCOUNT_BANNED" => {
            if let Some(email) = body.get("admin_email").and_then(|v| v.as_str()) {
                out.push_str(&format!("（请联系管理员 {}）", email));
            }
        }
        _ => {}
    }
    out
}

fn target_property() -> Value {
    json!({
        "type": "string",
        "description": "可选目标设备：同账号设备名称、主机名、备注或 key_id；省略时使用默认目标，只有一台在线且允许的机器时自动选择"
    })
}

fn tools_list() -> Value {
    json!([
        {
            "name": "agentlink_exec",
            "description": "在已授权（同账号且允许当前设备调用）的远程设备上执行一条非交互式 Shell 命令。返回 exit_code、stdout、stderr、duration_ms、route。修改系统、删除数据或关机等高风险操作前先向用户确认。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "command": {"type": "string", "description": "要在目标设备上执行的 Shell 命令"},
                    "cwd": {"type": "string", "description": "可选的工作目录"},
                    "timeout_sec": {"type": "integer", "description": "超时秒数，默认 60，范围 1-3600", "minimum": 1, "maximum": 3600},
                    "target": target_property()
                },
                "required": ["command"],
                "additionalProperties": false
            }
        },
        {
            "name": "agentlink_status",
            "description": "查询目标设备是否在线、主机信息、访问控制（ACL）模式与最近一次心跳。",
            "inputSchema": {"type": "object", "properties": {"target": target_property()}, "additionalProperties": false}
        },
        {
            "name": "agentlink_terminals",
            "description": "列出目标设备当前可用的交互式终端（Shell）及默认终端。",
            "inputSchema": {"type": "object", "properties": {"target": target_property()}, "additionalProperties": false}
        },
        {
            "name": "agentlink_devices",
            "description": "列出当前账号下的所有已绑定设备，以及哪些设备允许本机调用、是否在线。安装 CLI 并绑定后即可用它发现可操作的机器。",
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
    let explicit_target = args.get("target").and_then(|v| v.as_str());
    let outcome: Result<Value, String> = match name {
        "agentlink_exec" => match ctx.resolve_target(explicit_target).await {
            Ok(target) => match ctx.call_exec(&target, args).await {
                Ok(v) => {
                    let exit_code = v.get("exit_code").and_then(|x| x.as_i64()).unwrap_or(-1);
                    let is_error = exit_code != 0;
                    let payload = json!({
                        "ok": !is_error,
                        "target": target.masked(),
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
            Err(e) => Err(e),
        },
        "agentlink_status" => match ctx.resolve_target(explicit_target).await {
            Ok(target) => ctx.call_status(&target).await,
            Err(e) => Err(e),
        },
        "agentlink_terminals" => match ctx.resolve_target(explicit_target).await {
            Ok(target) => ctx.call_terminals(&target).await,
            Err(e) => Err(e),
        },
        "agentlink_devices" => ctx.call_devices().await,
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
                "instructions": "使用 agentlink_devices 查看同账号允许操作的机器；使用 agentlink_exec 在已授权设备上执行 Shell 命令，先用 agentlink_status 确认在线状态。修改系统、删除数据或关机等高风险操作前必须先征得用户确认。"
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
        config::server_http_base(&ctx.cfg),
        ctx.default_target
            .as_deref()
            .map(config::mask_key)
            .unwrap_or_else(|| "auto".to_string())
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
