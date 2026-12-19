# AgentLink

**面向 AI Agent 与开发者的跨平台、低占用、端到端加密远程控制与分布式中继管理平台。**

全部功能免费、不限设备数量。只需在官网注册账号并生成 Device Key，在本地电脑安装 Rust CLI，即可让异地 AI Agent 通过官方 API（或本地协同客户端）远程操控该电脑的完整 Shell 权限；同时也可以在网页控制台通过 Web Terminal 直接操作名下所有设备。

> 设计文档见仓库根目录的 [`Agentlink 产品与技术设计文档.md`](./Agentlink%20产品与技术设计文档.md)。

---

## 核心能力

| 模块 | 实现说明 |
| :--- | :--- |
| 官网与控制台 | 暗黑 / 浅色双主题 SPA（无构建步骤），所有文案、SEO、定价、FAQ、下载地址均来自后台 CMS |
| 账号体系 | 知名邮箱白名单、严格密码策略（10–64 位 / 3 类字符 / 弱密码与序列检测 / 禁止包含邮箱前缀）、Argon2id |
| 滑块人机验证 | 服务端轨迹分析：耗时、终点、纵向抖动、单调性、自然加减速；一次性 nonce + IP 绑定短时 token |
| 密码重置 | 6 位邮箱验证码（10 分钟、5 次尝试、60 秒冷却），SMTP / QQ 邮箱授权码后台配置（AES-256-GCM 加密存储），未配置时开发模式返回验证码 |
| 多邮箱 & OAuth | 主邮箱 + 备用邮箱绑定/切换/解绑；GitHub / LinuxDo OAuth 2.0 绑定与快捷登录，后台热配置 |
| 封禁与解封引导 | 管理员封禁（原因 / 期限）→ 会话吊销、设备断开、全端返回 `403 ACCOUNT_BANNED` + 动态 `admin_contact_email`；网站弹窗与 CLI 终端均清晰提示 |
| Key 管理 | `al_live_` 高熵 Key 仅展示一次，仅存 SHA-256 哈希；严格 1:1 设备绑定、重置、解绑、删除、备注；不限设备数量 |
| 双向 ACL | 每台设备独立 `allow_all / allow_list`；白名单模式强制已部署客户端的调用端 Ed25519 签名（时间戳 + nonce 防重放）并双重验签 |
| 端到端加密 | 设备身份 Ed25519 + X25519；控制通道 X25519 临时密钥交换 + HKDF-SHA256 + ChaCha20-Poly1305 加密帧与递增序号防重放 |
| 四级智能路由 | LAN 子网探测 → P2P 穿透候选 → 单方公网（含 NAT 机手动公网域名/IP + 端口 + 协议，服务端 SSRF 安全探测）→ 就近低拥挤中继 |
| 公网中继生态 | 社区节点心跳、限速上限、拥挤度、区域稀缺系数、在线稳定性系数、贡献值结算与防自刷（同账号流量剔除） |
| 公开中继看板 | 交互式脱敏矢量地图（城市级坐标、官方菱形 / 社区圆点 / 拥挤度着色 / 同城聚合气泡 / 筛选联动）、节点清单、贡献值总榜 / 月榜 |
| 设备监控 | 心跳与 4 秒遥测：CPU 总分核、内存 / Swap、磁盘容量、网络速率、GPU 字段、设备画像（主机名 / 类型 / OS / NAT） |
| Web Terminal | xterm.js + WebSocket 网关 → E2EE 设备通道 → 本地 PTY，支持 Ctrl+C、Tab、resize、Vim/Top，链路徽章与估算延迟 |
| 本地优先日志 | Shell / ACL / 中继 / 系统日志仅存设备本地（滚动 + 保留期），控制台按需经 E2EE 实时拉取；离线明确提示 |
| Rust CLI | `setup` 向导、`start/stop/restart/status`、`logs`、`relay`、`net`、`exec`、`panel`、`update`；守护进程自动重连与低占用 |
| 本地管理面板 | CLI 内嵌单二进制网页，仅监听 `127.0.0.1` + 随机访问令牌；状态总览、网络/代理/公网入口、中继、Key 与服务、ACL 只读、日志与脱敏诊断包 |
| 管理员后台 | 用户检索/详情/封禁/解封/踢下线/类型/角色、公告管理、全站配置（品牌/SEO/白名单/OAuth/SMTP）、页面 CMS（草稿→发布→历史回滚）、用户类型策略、中继巡检、审计日志 |

---

## 仓库结构

```
agentlink/
├── Agentlink 产品与技术设计文档.md   # 原始设计文档
├── backend/                         # 控制面 + 信令 + 设备网关 + 中继结算（Rust / Axum）
│   ├── src/main.rs                  # 路由、静态站点托管、安全响应头
│   ├── src/auth.rs                  # 注册/登录/滑块/重置/OAuth/会话与 CSRF
│   ├── src/account.rs               # 头像、多邮箱、密码、第三方绑定、会话
│   ├── src/keys.rs                  # Key 生命周期、绑定、ACL、公网入口探测、设备概览
│   ├── src/agent.rs                 # 官方 Agent API（exec / status / pty WS）
│   ├── src/device_ws.rs             # 设备加密 WebSocket 网关、PTY/日志/遥测转发
│   ├── src/relay.rs                 # 中继心跳、流量结算、地图与排行榜
│   ├── src/admin.rs                 # 管理后台全部接口
│   ├── src/public.rs                # 公开配置、页面 CMS、公告
│   ├── src/mailer.rs                # SMTP / QQ 邮箱发信与测试
│   ├── src/util.rs                  # 密码策略、滑块校验、AES-GCM、审计等
│   └── src/schema.sql               # SQLite 数据模型
├── cli/                             # 跨平台 Rust CLI（Host / Agent / Relay / 本地管理面板）
│   ├── src/daemon.rs                # 守护进程：加密 WS、远控执行、PTY、遥测、中继心跳
│   ├── src/panel.rs + panel.html    # 内嵌本地管理面板（127.0.0.1 + 令牌鉴权）
│   ├── src/commands.rs              # 全部 CLI 子命令
│   ├── src/crypto.rs / ctx.rs       # 设备身份、X25519、ChaCha20-Poly1305
│   └── src/autostart.rs             # Windows / Linux / macOS 开机自启
├── web/                             # 官网 + 控制台 + 管理后台（原生 JS SPA，无需构建）
│   ├── index.html / styles.css
│   └── js/{core,map,public,auth,console,admin,app}.js
├── scripts/
│   ├── smoke_test.py                # 60 项端到端冒烟测试
│   └── cargo-msvc.bat               # Windows 下加载 MSVC 环境的 cargo 包装
└── docs/PROTOCOL.md                 # 加密通道、API 与路由协议说明
```

---

## 快速开始

### 1. 环境要求

- Rust 1.80+（在 Rust 1.100 / Windows x64 上验证）
- Windows 需要 MSVC Build Tools 与 Windows SDK（`scripts/cargo-msvc.bat` 会自动加载 `vcvars64.bat`）
- 无其他外部服务依赖（数据库使用内置 SQLite，前端无构建步骤）

> Windows 小提示：本仓库的 `Cargo.toml` 为 `dev` profile 设置了 `debug = false`，用于规避部分环境下 `cl.exe -Z7` 在构建脚本中异常退出的问题，同时加速编译。

### 2. 构建

```bash
# Linux / macOS
cargo build --release -p agentlink-server -p agentlink-cli

# Windows（Git Bash / cmd）
scripts\cargo-msvc.bat build --release -p agentlink-server -p agentlink-cli
```

产物：`target/release/agentlink-server(.exe)` 与 `target/release/agentlink(.exe)`。

### 3. 启动控制面

```bash
# 在仓库根目录运行（web/ 目录会被自动发现）
PORT=8080 AGENTLINK_PUBLIC_URL=http://127.0.0.1:8080 ./target/release/agentlink-server
```

打开 <http://127.0.0.1:8080> 即可访问官网。

**默认超级管理员（首次启动自动初始化，请登录后立即修改密码）：**

- 邮箱：`admin@agentlink.dev`
- 密码：`Admin@AgentLink2026!`

首次启动还会写入 12 个官方中继节点与 9 个社区示例节点、6 位示例贡献者、3 条公告以及全站默认 CMS 页面文案，便于直接查看地图、排行榜与页面效果。

### 4. 安装并启动 CLI

```bash
# 1) 在控制台「设备与 Key」生成 Device Key（仅展示一次）

# 2) 交互式可视化安装向导（推荐）
agentlink setup

# 或非交互式（跳过开机自启注册）
agentlink setup --server http://127.0.0.1:8080 --key al_live_xxx --yes

# 3) 启动守护进程（后台运行，自动重连）
agentlink start

# 4) 查看状态 / 日志 / 本地面板
agentlink status
agentlink logs -n 50 --type system
agentlink panel --open        # http://127.0.0.1:19800/?token=...
```

### 5. 调用远程 Shell

**方式 A：官方 HTTP API（目标未开启 ACL 白名单时可用）**

```bash
curl -X POST http://127.0.0.1:8080/api/v1/agent/exec \
  -H 'Content-Type: application/json' \
  -d '{"key":"al_live_xxx","command":"uname -a","timeout_sec":60}'
```

**方式 B：已部署客户端的 Agent（自动 Ed25519 签名，支持 ACL 严格模式）**

```bash
agentlink exec --target al_live_目标Key --cmd "ls -la /tmp"
```

**方式 C：网页控制台 Web Terminal**

进入控制台 →「Web Terminal」→ 选择在线设备 → 自动建立加密终端会话。

---

## 环境变量

| 变量 | 默认值 | 说明 |
| :--- | :--- | :--- |
| `PORT` | `8080` | 控制面监听端口 |
| `AGENTLINK_DATA_DIR` | `data` | SQLite 数据库与头像存储目录 |
| `AGENTLINK_WEB_DIR` | 自动探测 `web/` | 前端静态文件目录 |
| `AGENTLINK_PUBLIC_URL` | `http://127.0.0.1:<PORT>` | 对外访问地址（OAuth 回调默认基于它生成） |
| `AGENTLINK_MASTER_KEY` | 开发默认值 | **生产必须修改**：用于 AES-256-GCM 加密 OAuth Client Secret 与 SMTP 授权码 |
| `AGENTLINK_COOKIE_SECURE` | `0` | 置 `1` 强制 Cookie `Secure`（HTTPS 部署时开启） |
| `AGENTLINK_ALLOW_PRIVATE_PROBE` | 未设置 | 仅本地开发：允许公网入口探测访问 127.0.0.1 / 内网（生产保持关闭以满足 SSRF 防护） |
| `AGENTLINK_HOME`（CLI） | 系统配置目录/agentlink | CLI 配置、密钥、日志目录 |
| `AGENTLINK_DEVICE_TYPE` / `AGENTLINK_GPU_NAME`（CLI） | 自动检测 | 手动覆盖设备类型 / GPU 名称 |

---

## 端到端加密与本地优先设计

1. **设备身份**：`agentlink setup` 在本地生成 Ed25519 身份密钥对与 X25519 加密密钥对，仅上报公钥；私钥保存在本机 `config.toml`（Unix 下权限 `600`）。
2. **加密 WebSocket 通道**：守护进程以 `X25519(device_box_secret, server_ephemeral_pub)` 协商，`HKDF-SHA256(salt=session_id, info="agentlink-ws-v1")` 派生会话密钥；上行与下行各自维护 64 位递增计数器，作为 ChaCha20-Poly1305 96 位 nonce 的后 8 字节，任何跳号/重放都会导致连接终止。
3. **Shell 执行**：`/api/v1/agent/exec` → 校验 Key、封禁状态、ACL（含调用端签名）→ 控制面经加密通道下发 `exec_req` → 设备本地执行（`cmd /C` 或 `sh -c`，支持 cwd / env / 超时强杀）→ 返回 `exit_code / stdout / stderr`。
4. **交互 PTY**：Web Terminal 或 Agent PTY 会话经同一加密设备通道转发 `pty_open / pty_input / pty_resize / pty_close` 与 `pty_data / pty_exit`；设备端使用 `portable-pty`（Linux/macOS PTY、Windows ConPTY）。
5. **本地优先日志**：命令、ACL 拦截、中继心跳与系统事件写入设备本地 `logs/{shell,acl,relay,system}.log`；控制台查看日志时由设备经加密通道实时读取并分页返回，平台不保存全量 Shell 输出。
6. **中继零知识**：社区中继节点仅上报心跳（地区、带宽、拥挤度、在线时长）与转发流量统计，不接触明文命令/输出；贡献值按 `有效转发字节 × 区域稀缺系数 × 在线稳定性系数` 结算，同账号 Key 互传流量自动剔除。

更多协议细节见 [`docs/PROTOCOL.md`](./docs/PROTOCOL.md)。

---

## 开发与测试

```bash
# 后端 / CLI 检查（Windows 使用 scripts\cargo-msvc.bat 代替 cargo）
cargo check -p agentlink-server -p agentlink-cli

# 启动控制面（本地测试公网入口探测时可加 AGENTLINK_ALLOW_PRIVATE_PROBE=1）
PORT=8080 ./target/debug/agentlink-server

# 运行端到端冒烟测试（60 项断言，覆盖注册/滑块/AI API/ACL/中继/CMS/封禁/本地面板等）
python scripts/smoke_test.py
```

前端为原生 ES2020 + CSS 变量，无打包步骤：修改 `web/` 后刷新浏览器即可；本地管理面板源码在 `cli/src/panel.html`，修改后重新编译 CLI 生效。

---

## 实现说明与生产部署建议

本仓库是一个可直接运行、功能闭环的完整实现，同时为保持"单命令可启动"做了以下工程取舍，均在设计文档允许范围内：

- **存储**：默认使用 SQLite（开启 WAL、外键、参数化查询）承载全部业务表；设计文档推荐的 PostgreSQL / Redis 可作为水平扩展替换项（`schema.sql` 字段与文档 §11 对齐，并补充了 `sessions / captcha_* / oauth_states / page_config_history` 等运行时表）。
- **信令与中继数据面**：设备/终端/远控均通过控制面加密 WebSocket 网关转发；NAT 类型判断、LAN `/24` 同网段检测、单方公网入口服务端探测、就近 Top-3 中继推荐与拥挤度避让已实现。跨公网 UDP 打洞（ICE/QUIC）与独立中继节点数据面转发作为后续演进方向，协议字段与路由层级已在控制面预留。
- **Shell / PTY 安全边界**：命令在目标设备本地通过参数化进程调用执行，后端不执行任何用户提交的 Shell 字符串；ACL 白名单的签名挑战覆盖时间戳与随机 nonce 并带 5 分钟窗口与重放缓存。
- **生产上线**：请置于 HTTPS 反向代理（TLS 1.3）之后，设置高强度 `AGENTLINK_MASTER_KEY`，修改默认管理员密码，关闭 `AGENTLINK_ALLOW_PRIVATE_PROBE`，并按需配置 SMTP 与 OAuth 参数。

---

## License

GNU Affero General Public License v3.0 (AGPL-3.0) © MrWoods1692 — 详见 [`LICENSE`](./LICENSE)。
