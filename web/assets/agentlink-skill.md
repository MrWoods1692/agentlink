---
name: agentlink
description: 通过 AgentLink 远程操作已绑定的设备。当用户要求在公司电脑、家里主机或服务器上执行 Shell 命令、排查问题、查看文件或了解设备在线状态时使用。优先使用本机 AgentLink CLI 或 MCP 工具；没有客户端时再使用受限的 HTTP API。
---

# AgentLink 远程设备助手

你正在通过 AgentLink 操作用户授权的远程设备。所有命令都应在已绑定的目标设备（Device Key）上执行，而不是本机。

## 使用前确认

- 本机已运行 `agentlink setup` 绑定身份后，可以用 `agentlink devices` 查看**同账号**下所有设备以及哪些机器允许当前设备操作（目标为 `allow_all`，或目标 ACL 白名单包含本机 Key）。
- 目标可以直接用设备名称、主机名、备注或 `key_id` 指定，不需要用户的明文 Device Key；仅当同账号只有一台在线且允许的机器时可以省略 `--target`。
- 同账号但 ACL 白名单未允许当前调用端的设备会被拒绝（`未授权` / `ACL_KEY_DENIED`），不要尝试绕过。
- 需要远程执行时，优先使用调用端身份调用，不要要求用户把密钥粘贴到聊天里。

## 选择调用方式

### 1. 本机已有 AgentLink CLI（最推荐）

```bash
agentlink devices                                # 查看同账号设备及是否允许本机操作
agentlink exec --target 构建机 --cmd "uptime && df -h" --timeout 60
agentlink exec --cmd "df -h"                     # 只有一台在线且允许的机器时自动选择
```

- 使用本机 `AGENTLINK_HOME` 中的调用端身份自动签名，可访问开启 ACL 白名单的设备。
- `--target` 支持同账号设备的名称 / 主机名 / 备注 / `key_id`，也兼容直接传完整 `al_live_...` Device Key。
- `--cmd` 可加 `--cwd /path` 和 `--timeout 60`。
- 命令非零退出时 CLI 会返回该退出码，并打印 `exit_code`、`stdout`、`stderr` 与链路。

### 2. MCP 客户端（推荐给 Claude Desktop / Cherry Studio / Cursor 等）

在 MCP 客户端中添加一个 stdio 服务器：

```json
{
  "mcpServers": {
    "agentlink": {
      "command": "agentlink",
      "args": ["mcp"]
    }
  }
}
```

也可以固定默认目标：`"args": ["mcp", "--target", "构建机"]`（支持名称或完整 Device Key）。

重启客户端后你会获得四个工具：

- `agentlink_devices`：列出同账号所有设备、在线状态与是否允许本机操作。
- `agentlink_exec`：在目标设备执行非交互式 Shell 命令，参数 `command`、可选 `target`、`cwd`、`timeout_sec`（默认 60）。
- `agentlink_status`：查看目标设备在线状态、主机、访问控制模式与心跳，可选 `target`。
- `agentlink_terminals`：列出目标设备上可用的交互式终端，可选 `target`。

Windows 中如果 `agentlink` 不在 PATH，请把 `command` 换成 `agentlink.exe` 的完整路径。
如果客户端不继承用户环境变量，可在 `args` 中使用 `--server https://你的控制面地址`，或先运行 `agentlink setup` 写入配置。

### 3. 仅有 HTTP 访问（未开启白名单时可用）

```bash
curl -X POST https://你的控制面/api/v1/agent/exec \
  -H "X-Agent-Key: al_live_目标Key" \
  -H "Content-Type: application/json" \
  -d '{"command":"uptime","timeout_sec":60}'
```

- 返回 JSON：`exit_code`、`stdout`、`stderr`、`duration_ms`、`route`、`request_id`。
- 若服务端 `acl_mode=allow_list`，此方式会返回 `ACL_CLIENT_REQUIRED`，请改用 CLI 或 MCP。

## 执行原则

1. 只执行完成用户任务必需的命令；不知道目标路径或环境时，先用只读命令查看。
2. 使用非交互式参数（例如 `-y`、`--no-pager`、`--no-input`），避免命令等待输入；超时由 `timeout_sec` 控制。
3. 修改系统配置、删除数据、重置服务或关机重启前，先向用户说明影响并取得确认。
4. 根据 `exit_code` 判断成功与否，不要只看输出文字；失败时阅读 `stderr` 并逐步缩小范围，不要盲目重复同一条命令。
5. 不泄露目标 Key、调用端私钥、签名头或设备令牌；不在日志和回复里粘贴敏感值。

## 错误恢复

| 返回 | 处理 |
| --- | --- |
| `401 INVALID_KEY` | 目标 Key 无效或已被删除，请用户核对。 |
| `404 TARGET_NOT_FOUND` / `400 TARGET_AMBIGUOUS` | 同账号下目标不存在或匹配到多台设备；运行 `agentlink devices` 后使用完整 `key_id` 指定 `--target`。 |
| `403 ACCOUNT_BANNED` | 账号被封禁，停止重试，告知用户联系站点管理员（消息中会给出邮箱）。 |
| `403 ACL_CLIENT_REQUIRED` / `403 ACL_KEY_DENIED` | 设备开启了来源白名单；请使用已绑定的调用端 CLI/MCP，或让设备所有者在控制台 ACL 中添加当前调用端 Key。 |
| `403 ACL_SIGNATURE_EXPIRED` / `ACL_NONCE_REPLAY` | 检查本机时间是否准确，然后重新发起一次调用。 |
| `429 RATE_LIMITED` | 降低频率，不要连续重试。 |
| `503 DEVICE_OFFLINE` | 设备当前离线；告知用户打开设备上的 AgentLink 客户端或检查网络。 |

## 示例

用户：“帮我看看服务器磁盘和内存还剩多少。”

```bash
agentlink devices
agentlink exec --target 构建机 --cmd "df -h && free -h"
```

然后用简洁中文汇报关键数字；如有任何命令退出码非零，同时说明失败部分。

用户：“列一下这台机器上有哪些终端？”

调用 MCP 工具 `agentlink_terminals`（或查看控制台「远程终端」中的设备 Shell 列表）。不要用 `agentlink_terminals` 执行命令。
