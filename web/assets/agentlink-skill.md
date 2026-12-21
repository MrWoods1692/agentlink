---
name: agentlink
description: 通过 AgentLink 安全操作用户授权的远程设备。当用户要求在公司电脑、家里主机或服务器上执行 Shell 命令、排查问题、查看文件或了解设备在线状态时使用。优先使用本机 AgentLink CLI 或 MCP 工具；没有客户端时再使用受限的 HTTP API。支持同账号设备发现、ACL 白名单、自动更新与后台守护进程管理。
---

# AgentLink 远程设备助手

你正在通过 AgentLink 操作用户授权的远程设备。所有远程命令都应在目标设备上执行，而不是本机。AgentLink 使用端到端加密通道和本机持有的 Ed25519 身份签名，**不要把 Device Key、私钥、签名头或面板令牌粘贴到聊天、日志或代码中**。

## 0. 快速决策流程

1. 本机是否已安装并绑定 CLI？运行 `agentlink status` 或 `agentlink devices`：
   - 若提示尚未初始化，先按「安装与绑定」处理。
   - 若已绑定，继续下一步。
2. 列出同账号设备：`agentlink devices`。
   - 关注三列：**在线**、**可操作**、**ACL**。
   - 只有 `可操作` 为「允许」的设备才应尝试执行；「未授权」表示目标 ACL 未允许本机 Key。
3. 选择目标：
   - 用户明确给出机器名 / 主机名 / 备注 / `key_id` 时，用 `--target <该值>`。
   - 未给出且只有一台「在线且允许」的机器时，可省略 `--target` 自动选择。
   - 有多台在线可用机器时必须让用户指定，或运行 `agentlink devices` 后给出候选列表。
4. 执行方式优先级：
   - **本机 CLI**：功能最完整，自动签名，支持所有 ACL 模式。
   - **MCP 工具**：适合 AI 客户端直接调用，支持可选 `target`。
   - **HTTP API**：仅在没有客户端且目标未开启白名单时使用；需要目标明文 Device Key。
5. 执行后必须根据 `exit_code` 判断结果，再用简洁中文汇报关键输出。

## 1. 安装与绑定

### 1.1 安装

- Windows：从官网下载页运行 `AgentLink-Setup-<版本>-x64.exe`。安装器默认安装到当前用户可写目录 `%LOCALAPPDATA%\Programs\AgentLink`，安装时终止旧版进程、清理旧版 `C:\Program Files\AgentLink` 和冲突 PATH 项；后续自动更新无需反复提权。安装向导会要求控制面地址和 Device Key。
- Linux / macOS：使用官网下载的对应平台二进制，放到可执行路径（如 `/usr/local/bin/agentlink`）。若安装目录非当前用户可写，更新时需要使用 `sudo agentlink update`。

### 1.2 绑定身份

交互式向导：

```bash
agentlink setup
```

非交互式 / 自动化：

```bash
agentlink setup --server https://你的控制面地址 --key al_live_xxxxxxxx --yes --relay false
```

说明：

- Device Key 在控制台「设备与 Key」生成，只完整显示一次；不要猜测或编造。
- `setup` 会生成 Ed25519 身份密钥与 X25519 加密密钥，只上报公钥；私钥保存在本机配置目录。
- 配置与日志默认位于系统配置目录下的 `agentlink/`，可用环境变量 `AGENTLINK_HOME` 覆盖。
- 绑定成功后会提示同账号可操作设备数量，并打印下一步命令。

### 1.3 守护进程

```bash
agentlink start             # 启动后台守护进程
agentlink stop              # 停止
agentlink restart           # 重启
agentlink status            # 本机绑定、在线状态、ACL、自动更新开关
agentlink logs -n 100       # 查看本地系统日志
agentlink logs -f --type shell  # 实时跟踪 Shell 日志：shell|acl|relay|system
agentlink panel --open      # 打开本地管理面板（127.0.0.1，随机令牌鉴权）
```

守护进程使用 `AGENTLINK_HOME/agentlink.lock` 单实例锁；重复启动会提示已有 PID 并退出，不会造成新旧版本同时连接。`agentlink panel --open` 在守护进程未运行时会自动启动它。

## 2. 发现同账号设备

```bash
agentlink devices
agentlink devices --json
```

输出字段要点：

| 字段 | 含义 |
| :--- | :--- |
| 名称 / 主机名 | 用户给设备设置的备注或上报主机名，可作为 `--target` |
| Key ID | 服务端设备 Key 记录 ID（`key_*`），最精确、不会重名的目标选择方式 |
| 在线 | 目标守护进程是否在线；离线时远程执行会失败 |
| 可操作 | 「允许」表示目标 `allow_all` 或目标 ACL 白名单包含本机 Key |
| ACL | `允许全部` 或 `白名单` |

`--json` 返回完整数据，包含 `key_id`、`device_id`、`hostname`、`remark`、`online`、`allowed`、`is_self`、`acl_mode` 等，适合脚本处理。

目标选择规则：

1. 以 `al_live_` 开头：按完整 Device Key 调用（兼容旧方式）。
2. 其他字符串：先精确匹配 `key_id` → `device_id` → 主机名 → 备注，再尝试唯一前缀匹配。
3. 匹配到多台时，AgentLink 会返回候选列表，要求使用完整 `key_id` 精确指定。
4. 未指定目标且只有一台在线且允许的机器时自动选择；多台或零台时给出明确错误。

## 3. 远程执行命令

### 3.1 CLI 基本用法

```bash
agentlink exec --target 构建机 --cmd "uptime && df -h" --timeout 60
agentlink exec --target key_abc123 --cmd "systemctl status nginx" --cwd /var/log
agentlink exec --cmd "df -h"   # 仅一台在线且允许的机器时自动选择
```

参数：

| 参数 | 说明 |
| :--- | :--- |
| `--target` | 目标设备：同账号设备名称、主机名、备注、`key_id`，或完整 `al_live_...` Device Key |
| `--cmd` | 要在目标设备执行的 Shell 命令，必填 |
| `--cwd` | 可选工作目录 |
| `--timeout` | 超时秒数，默认 60，范围 1–3600，服务端还会按账号类型限制最大值 |

行为：

- 本机身份自动签名，支持 ACL 白名单模式。
- 输出为目标 stdout；stderr 会写到本机 stderr；最后打印 `target`、`route`、`exit_code`、`duration_ms`、`request_id`。
- 目标命令非零退出时，CLI 以该退出码退出；脚本应按退出码判断结果。
- 每次调用会写入本机本地日志（可用 `agentlink logs --type shell` 查看）。

### 3.2 查询目标状态与终端

```bash
agentlink status --target 构建机
```

输出目标在线状态、ACL 模式、主机名、设备类型、操作系统、链路类型与最后心跳。MCP 中可用 `agentlink_status` 和 `agentlink_terminals` 完成同样工作；`agentlink_terminals` 只列出终端，不执行命令。

## 4. MCP 接入（AI 客户端推荐）

### 4.1 配置

在支持 stdio MCP 的客户端中加入：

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

固定默认目标时：

```json
{
  "mcpServers": {
    "agentlink": {
      "command": "agentlink",
      "args": ["mcp", "--target", "构建机"]
    }
  }
}
```

- Windows 中若 `agentlink` 不在 PATH，把 `command` 写成 `agentlink.exe` 的完整路径。
- 若客户端不继承用户环境变量，可在 `args` 中加 `--server https://你的控制面地址`。
- 环境变量 `AGENTLINK_TARGET` 可设置默认目标；工具调用时的 `target` 参数优先级更高。
- stdio 模式下 stdout 只承载 JSON-RPC 协议消息，日志写入 stderr，请勿把 stderr 当作协议输出。

### 4.2 工具

| 工具 | 参数 | 用途 |
| :--- | :--- | :--- |
| `agentlink_devices` | 无 | 列出同账号设备、在线状态、ACL 是否允许本机 |
| `agentlink_exec` | `command`（必填）、`target`、`cwd`、`timeout_sec` | 在目标设备执行非交互式 Shell 命令 |
| `agentlink_status` | `target` | 查询目标在线状态、主机与 ACL |
| `agentlink_terminals` | `target` | 列出目标可用终端（CMD / PowerShell / Bash / Zsh 等） |

所有工具的 `target` 都是可选的：省略时使用 MCP 启动参数或环境变量中的默认目标；若仍没有且只有一台在线且允许的机器，则自动选择。

### 4.3 手动验证

```bash
echo '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | agentlink mcp
```

返回 `agentlink_devices`、`agentlink_exec`、`agentlink_status`、`agentlink_terminals` 四个工具即表示 MCP 服务正常。

## 5. HTTP API（仅在必要时）

只在没有本机客户端，且目标设备 `acl_mode=allow_all` 时使用：

```bash
curl -X POST https://你的控制面/api/v1/agent/exec \
  -H "Content-Type: application/json" \
  -H "X-Agent-Key: al_live_目标设备Key" \
  -d '{"command":"uptime","cwd":"/tmp","timeout_sec":60}'
```

成功响应：

```json
{
  "request_id": "req_...",
  "exit_code": 0,
  "stdout": "...",
  "stderr": "",
  "duration_ms": 32,
  "route": "relay"
}
```

限制：

- HTTP 方式需要目标明文 Device Key，且不能按设备名称 / `key_id` 解析。
- 目标开启 `allow_list` 时会返回 `ACL_CLIENT_REQUIRED`，必须改用 CLI 或 MCP 提供调用端签名。
- 不要在没有 HTTPS 的链路上发送 Key。

## 6. ACL 与同账号权限

- `allow_all`（默认）：新 Key 创建后即为该模式，拥有目标 Key 或同账号已签名调用端即可执行。官方接口即使附带了无效 / 不完整的调用端身份头，也不会因此返回 403；调用端头只是可选元数据。
- `allow_list`（需显式修改）：目标设备只允许白名单中的调用端 Key 执行；服务端会校验 `X-Caller-Key`、`X-Timestamp`、`X-Nonce`、`X-Signature`，并拒绝复用 nonce。
- 同账号不等于绕过 ACL：即使目标属于同一账号，如果目标白名单未包含本机 Key，也会被拒绝。
- 被拒绝时，让账号所有者在控制台「设备与 Key → 访问控制」中把本机 Key 加入目标白名单，或把目标改成 `allow_all`。不要尝试伪造签名或复用 nonce。
- 更换 / 重置本机 Key 后，需要重新加入目标白名单。

## 7. 更新与维护

```bash
agentlink update --check       # 仅检查版本，不下载安装
agentlink update               # 下载、校验、替换并按需重启守护进程
agentlink update --auto on     # 开启后台自动更新（默认）
agentlink update --auto off    # 关闭后台自动更新
```

说明：

- 守护进程默认每 6 小时检查一次新版本；首次检查延迟 120 秒。可用 `AGENTLINK_UPDATE_INITIAL_SECS` / `AGENTLINK_UPDATE_INTERVAL_SECS` 调整。
- 自动更新会在下载后校验文件格式与版本，再由独立助手替换程序；Windows 上若安装目录受保护，后台静默更新会跳过并提示在面板点击更新（UAC 提权），重新安装到用户目录后无需提权。
- 更新过程会停止旧守护进程、替换文件、清理 `*.old.exe` 备份，并用新版本重启；不会留下两个版本同时运行。
- 更新失败时保留原版本。查看 `agentlink logs --type system` 中的 `update_available`、`update_installed`、`update_failed` 事件。

## 8. 网络与中继

```bash
agentlink net status              # 本机 IP、NAT 类型、公网映射入口
agentlink net test                # 控制面可达性、延迟、公网出口 IP
agentlink relay status            # 中继节点状态、贡献值
agentlink relay enable|disable    # 开启/关闭中继贡献
agentlink relay limit 10mbps      # 限制贡献带宽
agentlink relay name 我的节点      # 设置节点名称
```

远程执行的链路 `route` 可能是 `lan`、`public` 或 `relay`；当前版本数据面统一经控制面加密网关转发，中继贡献地图仅展示节点自报信息。

## 9. 安全与执行原则

1. 只执行完成用户任务必需的命令；不知道目标路径或环境时，先用只读命令查看（如 `pwd`、`ls -la`、`uname -a`、`df -h`）。
2. 使用非交互式参数（`-y`、`--no-pager`、`--no-input`），避免命令等待输入；超时由 `--timeout` / `timeout_sec` 控制。
3. 修改系统配置、删除数据、重置服务、关机或重启前，先向用户说明影响并取得确认。
4. 根据 `exit_code` 判断成功与否，不要只看输出文字；失败时阅读 `stderr` 并逐步缩小范围，不要盲目重复同一条命令。
5. 不泄露目标 Key、调用端私钥、签名头、设备令牌或面板令牌；不在日志和回复里粘贴敏感值。
6. 用户说“我名下的机器 / 公司电脑 / 家里主机”时，先运行 `agentlink devices` 发现，不要凭空假设目标 Key。
7. 操作前确认目标设备在线且 `allowed=true`；不尝试绕过 ACL。

## 10. 错误恢复

| 返回 | 处理 |
| :--- | :--- |
| `尚未初始化，请先运行 agentlink setup` | 引导用户运行 `agentlink setup` 绑定 Key。 |
| `404 TARGET_NOT_FOUND` | 同账号下没有匹配设备；运行 `agentlink devices` 后使用准确名称或完整 `key_id`。 |
| `400 TARGET_AMBIGUOUS` | 匹配到多台设备；列出候选并要求用户指定完整 `key_id`。 |
| `403 ACL_CLIENT_REQUIRED` / `403 ACL_KEY_DENIED` | 仅在目标显式开启 `allow_list` 时出现：请求没有有效调用端签名，或调用端不在白名单中。改用 CLI / MCP，或让所有者在控制台添加本机 Key；`allow_all` 目标不应因调用端头无效而报此错。 |
| `403 ACL_SIGNATURE_EXPIRED` / `ACL_NONCE_REPLAY` | 检查本机时间同步后重试一次。 |
| `503 DEVICE_OFFLINE` | 目标离线；提示用户在目标机器运行 `agentlink start` 或检查网络。 |
| `429 RATE_LIMITED` | 降低调用频率，不要连续重试。 |
| `403 ACCOUNT_BANNED` | 账号被封禁，停止重试；告知用户联系响应中的管理员邮箱。 |
| `401 INVALID_KEY` | 目标 Key 无效或已删除，请用户核对。 |
| 更新失败 / `update_failed` | 查看 `agentlink logs --type system`；目录无写权限时使用 sudo 或重新安装到用户目录。 |

## 11. 典型示例

### 示例 A：查看远程服务器磁盘与内存

用户：“帮我看看服务器磁盘和内存还剩多少。”

```bash
agentlink devices
agentlink exec --target 构建机 --cmd "df -h && free -h"
```

用简洁中文汇报关键数字；如有命令退出码非零，同时说明失败部分。

### 示例 B：多台设备时先确认目标

用户：“在我名下的机器上看看 nginx 状态。”

```bash
agentlink devices
# 假设输出中有两台在线允许设备
agentlink exec --target 生产服务器 --cmd "systemctl status nginx --no-pager"
```

如果有多台候选且用户未指定，先列出候选并询问，不要自行猜测。

### 示例 C：ACL 被拒

用户：“执行 `uptime`，但报了 ACL_KEY_DENIED。”

```bash
agentlink devices --json   # 确认目标 allowed=false
```

告诉用户：目标设备白名单未包含当前机器 Key，需要在控制台 ACL 中添加当前调用端 Key，或把目标改为允许全部。

### 示例 D：Windows 目标列出终端

调用 MCP 工具 `agentlink_terminals`，参数 `{"target":"办公机"}`。它只列出终端，不执行命令。需要执行时再用 `agentlink_exec` 并带上 `command`。

### 示例 E：检查更新

```bash
agentlink update --check
agentlink update --auto off
```

## 12. 相关文档

- 使用文档：`https://agentlink.mrcwoods.com/#/docs`
- 协议与接口：`docs/PROTOCOL.md`
- 部署与运维：`docs/DEPLOYMENT.md`
- 管理员手册：`docs/ADMIN.md`
