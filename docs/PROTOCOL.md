# AgentLink 协议与接口说明

## 1. 设备接入与加密通道

### 1.1 设备绑定 `POST /api/v1/devices/bind`

请求体（由 `agentlink setup` 生成）：

```json
{
  "key": "al_live_...",
  "machine_fingerprint": "sha256(...)",
  "device_pubkey": "<base64 Ed25519 公钥 32B>",
  "box_pubkey": "<base64 X25519 公钥 32B>",
  "hostname": "build-node",
  "device_type": "desktop|server|laptop|vm|container",
  "os_info": "Linux 6.8 ...",
  "hw_spec": { "...": "..." },
  "nat_type": "nat|public|loopback",
  "lan_ips": ["192.168.1.10"],
  "local_listen_port": 19900
}
```

- 同一 Key 仅允许一个 `machine_fingerprint`，其他机器绑定返回 `409 KEY_BOUND`。
- 账号封禁返回 `403 ACCOUNT_BANNED` 并附带 `admin_email` / `reason` / `banned_until`。

### 1.2 设备 WebSocket `GET /ws/device`

查询参数：`key`、`ts`（Unix 秒）、`nonce`（至少 16 字节随机数的 hex）、`sig = base64(Ed25519Sign(device_key, "ws:<ts>:<nonce>"))`。

1. 服务端校验 Key、封禁状态、设备公钥与签名（时间窗口 ±300s，nonce 5 分钟内不可复用）。
2. 服务端发送明文握手帧：
   ```json
   {"type":"hello","session_id":"wss_...","box_pub":"<base64 X25519 临时公钥>","heartbeat_interval":5}
   ```
3. 双方派生会话密钥：
   ```
   shared = X25519(device_box_secret, server_ephemeral_pub)   // 设备侧
   key    = HKDF-SHA256(ikm=shared, salt=session_id, info="agentlink-ws-v1", len=32)
   ```
4. 之后所有帧均为 ChaCha20-Poly1305 密文信封：
   ```json
   {"t":"e","n":0,"d":"<base64 ciphertext>"}
   ```
   `n` 为从 0 开始严格递增的 64 位计数器；nonce = `0x00000000 || n.to_be_bytes()`。任一方收到非期望序号或解密失败即断开连接。

### 1.3 设备消息类型（加密帧内 JSON）

| type | 方向 | 主要字段 |
| :--- | :--- | :--- |
| `heartbeat` / `heartbeat_ack` | 双向 | `server_time` |
| `telemetry` | 设备 → 服务端 | `metrics`（cpu/mem/disk/net/gpu）、`hw_spec`、`os_info`、`hostname`、`device_type` |
| `exec_req` | 服务端 → 设备 | `request_id`、`command`、`cwd`、`timeout_sec`、`env` |
| `exec_res` | 设备 → 服务端 | `request_id`、`exit_code`、`stdout`、`stderr` |
| `logs_pull` / `logs_res` | 双向 | `request_id`、`category`、`limit`、`offset`、`query` / `total`、`logs` |
| `pty_open` / `pty_resize` / `pty_input` / `pty_close` | 服务端 → 设备 | `session_id`、`cols`、`rows`、`shell`（可选，终端 profile id，空/auto 为设备默认） / `data`(base64) |
| `pty_data` / `pty_exit` | 设备 → 服务端 | `session_id`、`data`(base64) / `code` |
| `shells_req` / `shells_res` | 双向 | `request_id` / `shells:[{id,label,path,args}]`、`default`、`platform`；设备端自动检测已安装的 Shell / 终端 |
| `kicked` | 服务端 → 设备 | `reason` (`account_restricted` 等) |

---

## 2. 官方 Agent API

### 2.1 `POST /api/v1/agent/exec`

请求头：

- `X-Agent-Key: <target_key>`（目标设备明文 Key；也可在请求体 `key` 字段提供）
- ACL 白名单模式必需：`X-Caller-Key: <caller_key>`、`X-Timestamp: <unix秒>`、`X-Nonce: <随机串>`、`X-Signature: base64(Ed25519Sign(caller_device_key, "<timestamp>:<nonce>"))`

请求体：

```json
{
  "key": "al_live_...",
  "command": "ls -la",
  "cwd": "/tmp",
  "timeout_sec": 60,
  "env": {"FOO": "bar"}
}
```

**同账号目标解析（无需目标明文 Key）**：已绑定并签名的调用端可以不传 `key` / `X-Agent-Key`，改为传 `target_key_id`（或别名 `key_id`）或 `target`（同账号设备 `key_id`、`device_id`、主机名、备注或唯一前缀），同时携带上述 `X-Caller-Key` 等签名头。服务端只在调用端所属账号（`device_keys.user_id`）内解析目标，并继续执行目标 ACL 校验：目标为 `allow_all` 时允许；目标为 `allow_list` 时必须存在 `key_acl_rules(target_key_id, caller_key_id)`，否则返回 `403 ACL_KEY_DENIED`。这样新安装并绑定 Key 的 CLI 可以直接操作同账号允许的机器。

成功响应：`request_id / exit_code / stdout / stderr / duration_ms / route`（`route ∈ lan|p2p|public|relay`）。

错误码：

| HTTP | error | 说明 |
| :--- | :--- | :--- |
| 401 | `INVALID_KEY` | Key 不存在或已失效 |
| 400 | `TARGET_REQUIRED` | 未提供目标明文 Key 或同账号目标选择参数 |
| 403 | `ACCOUNT_BANNED` | 账号封禁，响应包含 `admin_email` / `reason` / `banned_until` |
| 403 | `ACL_CLIENT_REQUIRED` | 目标开启白名单，禁止未部署客户端的 Agent 直调；按名称/ID 调用但缺少调用端签名也会返回此错误 |
| 403 | `ACL_KEY_DENIED` | 调用端 Key 不在白名单或签名无效，或同账号目标未允许当前调用端 |
| 403 | `ACL_SIGNATURE_EXPIRED` | 调用端签名时间戳过期 |
| 403 | `ACL_NONCE_REPLAY` | 调用端 nonce 被重放 |
| 404 | `TARGET_NOT_FOUND` | 同账号下未找到匹配的目标设备 |
| 400 | `TARGET_AMBIGUOUS` | 目标选择器匹配到多台设备，需使用完整 `key_id` |
| 429 | `RATE_LIMITED` | 超过用户类型 API 每分钟速率上限 |
| 503 | `DEVICE_OFFLINE` | 目标设备离线 |

默认策略为 `allow_all`：新 Key 无需任何额外配置即可被官方接口调用，调用端身份头（`X-Caller-Key` 等）只是可选元数据；即使携带了格式错误的调用端头，只要目标仍是 `allow_all`，请求不会被拒绝。只有用户显式把目标改为 `allow_list` 时，服务端才强制校验调用端签名并检查 `key_acl_rules`，否则返回 `ACL_CLIENT_REQUIRED` / `ACL_KEY_DENIED`。

### 2.2 `GET /api/v1/agent/status?key=<target_key>`

返回 `status`、`online`、`key_id`、`acl_mode`、`device{...}`、`latest_announcement`。

同账号目标：`GET /api/v1/agent/status?key_id=<目标Key记录ID>`（或 `?target=<名称/hostname/备注/key_id>`）配合 `X-Caller-Key` 签名头；仅返回同账号且 ACL 允许的目标，否则返回 `ACL_KEY_DENIED`。

### 2.3 `GET /api/v1/agent/terminals?key_id=<目标Key记录ID>`（或 `?key=<target_key>`）

返回目标设备实时检测到的可用终端：`shells:[{id,label,path,args}]`、`default`、`platform`。控制台登录 Cookie 或 `X-Agent-Key` 鉴权（白名单模式同样校验调用端签名）。也可用 `?key_id=` / `?target=` + `X-Caller-Key` 签名头解析同账号且允许的目标。

### 2.3.1 `GET /api/v1/caller/devices`（同账号设备发现）

请求头：`X-Caller-Key`、`X-Timestamp`、`X-Nonce`、`X-Signature`（与本机绑定设备私钥签名，规范串同上）。

返回当前调用端所属账号下的全部已绑定设备（不包含任何明文 Key）：

```json
{
  "caller": {"key_id": "key_...", "device_id": "dev_...", "hostname": "caller-pc", "remark": "本机"},
  "devices": [
    {"key_id": "key_...", "device_id": "dev_...", "name": "构建机", "remark": "构建机", "hostname": "build-node",
     "device_type": "server", "os_info": "...", "online": true, "last_seen_at": "...", "current_route": "relay",
     "acl_mode": "allow_list", "allowed": true, "is_self": false, "key_display": "al_live_xxxx••••1234"}
  ],
  "server_time": "..."
}
```

`allowed` 表示该目标是否允许当前调用端操作：本机为 `true`；目标 `allow_all` 为 `true`；目标 `allow_list` 时仅当白名单包含当前调用端 Key 才为 `true`。`agentlink devices` 与 MCP `agentlink_devices` 工具基于此接口实现。

### 2.4 `WSS /api/v1/agent/pty`

- 控制台：浏览器自动携带登录 Cookie，`?key_id=<目标Key记录ID>&cols=100&rows=30&shell=<可选终端id>` 并强制 `Origin` 同源校验（后台接口校验归属）。
- Agent：`X-Agent-Key` 请求头（白名单模式需同时携带调用端签名头）。
- `shell` 省略或为空 / `auto` 时使用设备默认 Shell（Unix 为 `$SHELL`，Windows 为 `cmd.exe`）；指定其他 `id` 可打开 CMD、PowerShell、PowerShell 7+、WSL、Git Bash、Zsh、Fish、Bash、Nushell 等任意已安装终端。

消息：服务端 → 客户端 `{"type":"ready","session_id","route",...}` / `{"type":"output","data":"<base64>"}` / `{"type":"exit","code"}`；客户端 → 服务端 `{"type":"input","data":"<base64>"}` / `{"type":"resize","cols","rows"}`。

---

## 3. 控制器与后台接口概览

| 分组 | 路径 |
| :--- | :--- |
| 滑块验证 | `POST /api/v1/captcha/slider/challenge`、`POST /api/v1/captcha/slider/verify` |
| 认证 | `POST /api/v1/auth/{register,login,logout}`、`GET /api/v1/auth/me`、`GET /api/v1/auth/oauth/{github,linuxdo}/{start,callback}`；`register` 提交注册申请（返回 `202 {"ok":true,"status":"pending"}`，不创建账号、不发放会话，需管理员审批） |
| 账号 | `GET /api/v1/account/emails`、`POST /api/v1/account/emails/{id}/{primary,remove}`、`PUT /api/v1/account/{profile,password}`、`POST /api/v1/account/avatar`、`GET/DELETE /api/v1/account/oauth*`、`GET /api/v1/account/sessions` |
| Key/设备 | `GET/POST /api/v1/keys`、`PATCH/DELETE /api/v1/keys/{id}`、`POST /api/v1/keys/{id}/{reset,unbind}`、`GET/PUT /api/v1/keys/{id}/acl`、`GET /api/v1/keys/{id}/telemetry`、`POST /api/v1/keys/{id}/logs/pull`、`GET /api/v1/keys/{id}/usage` |
| 设备侧 | `POST /api/v1/devices/bind`、`POST /api/v1/devices/public-endpoint`、`POST /api/v1/devices/public-endpoint/clear`、`GET /api/v1/device/overview`、`GET /api/v1/device/relay-status`、`GET /api/v1/caller/devices` |
| 中继 | `POST /api/v1/relay/{heartbeat,traffic}`、`GET /api/v1/relay/nearest`、`GET /api/v1/relay/my`、`PATCH /api/v1/relay/my/{id}`、`GET /api/v1/public/relay-map`、`GET /api/v1/public/leaderboard?period=all|month` |
| 公开 | `GET /api/v1/public/{site-config,stats,pages/{slug},announcements}` |
| 公告 | `GET /api/v1/announcements`、`POST /api/v1/announcements/{id}/read` |
| 管理后台 | `/api/v1/admin/{overview,users,users/{id}/*,keys/{id}/unbind,user-types,settings,registrations,registrations/{id}/*,pages,pages/{slug}*,announcements,announcements/{id}*,relays,relays/{id}*,audit}` |

注册申请与审批（不再有邮箱验证码 / 密码重置接口）：

- `POST /api/v1/auth/register` body `{email, password, nickname, reason?, captcha_token?}`：校验邮箱白名单、密码策略、滑块人机验证后写入 `registration_requests(status='pending')`，返回 `202 {"ok":true,"status":"pending","message":"注册申请已提交，管理员审核通过后即可登录"}`。同邮箱已有待审批申请返回 `409 REGISTER_PENDING`，已注册返回 `409 EMAIL_TAKEN`。
- `GET /api/v1/admin/registrations?status=pending|approved|rejected&q=&page=&per_page=`：管理员查看申请列表。
- `POST /api/v1/admin/registrations/{id}/approve` body 可选 `{user_type_id}`：通过后创建 `users(status='active')` 与主邮箱记录，写入审计 `admin.registration_approved`；重复审批返回 `409 REQUEST_REVIEWED`；每日注册人数上限在审批时校验。
- `POST /api/v1/admin/registrations/{id}/reject` body `{note?}`：驳回申请并写入审计 `admin.registration_rejected`。
- 已移除：`/api/v1/auth/reset/send`、`/api/v1/auth/reset/confirm`、`/api/v1/account/emails/request`、`/api/v1/account/emails/verify`、`/api/v1/admin/smtp/test`，以及设置项 `email_verification_enabled` 与 `smtp`。密码重置由管理员人工处理，已登录用户可在「账号与安全」修改密码。

所有浏览器写操作使用 `al_session` HttpOnly Cookie + `X-CSRF-Token`（由 `/api/v1/auth/me` 返回）；CLI / Agent 使用 `X-Agent-Key` 或调用端签名头，不依赖 Cookie。

---

## 4. 四级路由判定

1. **LAN 直连**：调用端与目标设备都上报了同一 RFC1918 `/24` 子网地址（或回环）时选择 `lan`。
2. **P2P 穿透**：不同子网但双方 NAT 类型均支持打洞时进入 `p2p` 层级（协议预留，数据面当前回落至加密网关）。
3. **单方公网直连**：目标设备通过 `net public-endpoint set` 配置了公网域名/IP + 映射端口并通过服务端 SSRF 安全探测（或 NAT 类型为 `public`）时选择 `public`。
4. **中继兜底**：其余情况选择 `relay`，控制面按就近 Top-3 中继（距离 + 拥挤度加权）推荐节点。

`device.current_route` 会在每次 `agent/exec` 后更新并展示在控制台与 Web Terminal 状态栏。

---

## 5. 贡献值计算与防自刷

```
贡献值 = 有效转发字节 × 区域稀缺系数 × 在线稳定性系数
```

- **区域稀缺系数**：按节点所在城市 1500km 半径内在线社区节点数量计算：0 个 → 2.0，1 个 → 1.8，2–3 → 1.5，4–6 → 1.3，7–12 → 1.15，更多 → 1.0。
- **在线稳定性系数**：`0.6 + 0.4 × min(1, 连续在线小时数 / 72)`。
- **防自刷**：上报流量时如调用端 Key 与目标 Key 属于同一账号（或为同一 Key），全部字节计入 `self_transfer_excluded_bytes` 并从有效流量中剔除；审计日志记录中继加入/配置/禁用等事件。
