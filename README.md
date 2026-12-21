<p align="center">
  <img src="web/assets/logo.svg" width="96" height="96" alt="AgentLink Logo">
</p>

<h1 align="center">AgentLink</h1>

<p align="center"><strong>面向 AI Agent 与开发者的跨平台、低占用、端到端加密远程控制平台，提供 Agent Skill 与 MCP 接入。</strong></p>

<p align="center">官网与在线控制台：<a href="https://agentlink.mrcwoods.com">https://agentlink.mrcwoods.com</a></p>

全部功能免费、不限设备数量。只需在官网上传注册申请、审核通过后登录并生成 Device Key，在本地电脑安装 Rust CLI，即可让异地 AI Agent 通过官方 API（或本地协同客户端）远程操控该电脑的完整 Shell 权限；同时也可以在网页控制台通过 Web Terminal 直接操作名下所有设备。

---

## 它能做什么

| 能力 | 说明 |
| :--- | :--- |
| 界面设计 | Apple 风格极简界面（中性灰阶 + 克制的蓝色强调、Light / Dark / System 双主题、细腻圆角与轻阴影），官网与控制台共享设计令牌，全站响应式适配；零 Tailwind，纯手写 CSS |
| 远程 Terminal | 浏览器或 CLI 交互式 PTY 终端，自动检测并切换目标设备上的所有终端 / Shell（Windows：CMD、Windows PowerShell / PowerShell 7+、WSL、Git Bash、MSYS2；Linux / macOS：Bash、Zsh、Fish、sh、Dash、Ksh、Tcsh、Nushell、Elvish、Xonsh 等），支持 Ctrl+C、Tab、resize、Vim/Top |
| 远程 Shell 执行 | 官方 Agent API 或 CLI 发起命令，目标设备本地执行并返回 `exit_code / stdout / stderr` |
| Device Key | `al_live_` 高熵 Key 仅完整展示一次、仅存 SHA-256 哈希；严格 1:1 绑定一台设备，可重置 / 解绑 / 删除 |
| 访问控制 ACL | 每台设备可配置 `allow_all` 或 `allow_list` 白名单；白名单模式要求调用端使用 Ed25519 对时间戳与随机 nonce 签名 |
| 端到端加密 | 设备身份 Ed25519 + X25519 密钥交换 + HKDF-SHA256 + ChaCha20-Poly1305 加密帧，递增序号防重放 |
| 网络探测与路由建议 | LAN 子网探测、NAT 类型判断与就近中继节点推荐；远程执行命令与终端经控制面加密 WebSocket 网关转发 |
| 社区中继网络 | 公网节点可登记贡献状态并设置限速；官网提供中继地图与贡献榜。**当前版本尚未实现独立中继数据转发**，远程连接仍经控制面加密网关；中继数据面为后续规划 |
| 贡献统计 | 节点主动上报带宽、在线时长与流量统计；当前为自报数据展示，不构成真实中继流量结算 |
| AI Agent 接入 | 使用文档、可下载的 Agent Skill（含完整安装 / 发现 / 执行 / 排错流程）、MCP stdio 服务（`agentlink_devices` / `agentlink_exec` / `agentlink_status` / `agentlink_terminals`） |
| 设备监控 | 心跳与 4 秒遥测：CPU 总分核、内存、Swap、磁盘、网络、设备画像（主机 / OS / NAT 类型） |
| 本地优先日志 | Shell / ACL / 中继 / 系统日志仅存本地设备并自动滚动清理；控制台按需经加密通道实时拉取，离线明确提示 |
| 账号与注册 | 注册申请 + 管理员审批制、知名邮箱白名单、严格密码策略、滑块人机验证、GitHub / LinuxDo 快捷登录；不依赖邮箱验证码或 SMTP 发件 |
| 本地管理面板 | CLI 内嵌单二进制网页，仅监听 `127.0.0.1` 并需随机访问令牌；可查看状态、网络 / 代理、中继贡献、Key 与服务、ACL 预览、本地日志与脱敏诊断包 |
| 可配置官网 | 暗黑 / 浅色双主题；Hero、路由展示、功能卡片、定价、FAQ、下载地址、法律页均支持在线配置 |

---

## 仓库结构

```
agentlink/
├── backend/            # 控制面、Agent API、加密设备网关、中继结算、公开接口（Rust / Axum + SQLite）
├── cli/                # 跨平台 Rust CLI：setup / 守护进程 / 本地 PTY / 中继 / 本地面板
├── web/                # 官网 + 用户控制台（原生 JS + CSS，无构建步骤）
│   └── assets/logo.svg # AgentLink 品牌图标
├── docs/
│   ├── PROTOCOL.md     # 加密通道、API 与路由协议
│   └── ADMIN.md        # 管理员操作手册
├── scripts/
│   ├── smoke_test.py   # 60 项端到端冒烟测试
│   └── cargo-msvc.bat  # Windows 下加载 MSVC 环境的 cargo 包装
└── Agentlink 产品与技术设计文档.md
```

---

## 快速开始

### 1. 环境要求

- Rust 1.80+（已在 Rust 1.100 / Windows x64 验证）
- Windows 需安装 MSVC Build Tools 与 Windows SDK（用 `scripts\cargo-msvc.bat` 包装命令会自动加载 `vcvars64.bat`）
- 无其他外部服务依赖：数据库使用内置 SQLite，前端无需构建

### 2. 构建

```bash
# Linux / macOS
cargo build --release -p agentlink-server -p agentlink-cli

# Windows（Git Bash / cmd）
scripts\cargo-msvc.bat build --release -p agentlink-server -p agentlink-cli
```

产物位于 `target/release/agentlink-server(.exe)` 与 `target/release/agentlink(.exe)`。

### 3. 启动服务

```bash
# 在仓库根目录执行（会自动发现 web/ 静态站点）
PORT=8080 AGENTLINK_PUBLIC_URL=http://127.0.0.1:8080 ./target/release/agentlink-server
```

打开 <http://127.0.0.1:8080> 即可访问官网。系统不会生成演示用户、示例中继节点、示例流量或示例公告；用户、设备、节点与公告全部来自真实注册、真实心跳和管理员发布。首次启动只初始化必要的系统配置（用户类型、站点默认配置与页面文案）。如需创建第一位管理员，请在启动前显式设置 `AGENTLINK_ADMIN_USERNAME`、`AGENTLINK_ADMIN_EMAIL`、`AGENTLINK_ADMIN_PASSWORD`（三者必须同时提供）。

### 4. 注册并生成 Device Key

1. 打开官网点击「免费开始」提交注册申请（填写昵称、常用邮箱、密码与可选申请说明）；等待管理员在「管理后台 → 注册审批」中通过后，再用同一邮箱或用户名登录。注册采用申请审批制，不会发送任何邮件验证码。
2. 进入控制台 →「设备与 Key」→ 点击「生成 Key」。
3. 完整复制只展示一次的 Device Key（`al_live_...`），妥善保存。

### 5. 安装并启动 CLI

```bash
# 交互式安装向导（推荐）：绑定 Key、检测 NAT、可选开启中继贡献与开机自启
agentlink setup

# 或非交互式
agentlink setup --server http://127.0.0.1:8080 --key al_live_xxx --yes

# 启动守护进程
agentlink start

# 查看设备在线状态与公告
agentlink status

# 打开本地管理面板（仅监听 127.0.0.1，使用随机令牌鉴权）
agentlink panel --open        # http://127.0.0.1:19800/?token=...
```

### 6. 远程调用 Shell

**方式 A：官方 HTTP API（目标设备未开启 ACL 白名单时可用）**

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

进入控制台 →「Web Terminal」→ 选择在线设备，在工具栏的终端下拉框中切换目标设备已有的任意终端 / Shell（自动检测），即可在浏览器内打开加密终端。

---

## CLI 常用命令

```bash
agentlink setup [--server URL] [--key KEY] [--yes] [--relay true|false] [--limit 10mbps]
agentlink start | stop | restart | status
agentlink devices [--json]
agentlink exec [--target <KEY|名称|主机名|备注|KEY_ID>] --cmd "<command>" [--cwd DIR] [--timeout 60]
agentlink status [--target <目标设备>]
agentlink mcp [--target <KEY|名称|主机名|KEY_ID>] [--server URL]
agentlink panel [--open] [--port 19800]
agentlink relay status | enable | disable | limit <rate> | name <node_name>
agentlink net status | test | mode <direct|system|proxy|custom> [--proxy URL] [--bind IP]
agentlink net public-endpoint set --host <host> --external-port <port> [--local-port 19900] [--proto tcp|udp|both]
agentlink net public-endpoint verify | clear
agentlink update [--check] [--auto on|off]
```

配置与日志默认保存在系统配置目录下的 `agentlink/`（可用 `AGENTLINK_HOME` 修改）。CLI 在 `setup` 时生成设备身份密钥并仅上报公钥；私钥保存在本机配置中。

### 同账号设备直连操作

`agentlink setup` 绑定一个 Device Key 后，本机即成为该账号的已签名调用端。运行 `agentlink devices` 可以列出**同账号下的全部已绑定设备**，并标记哪些设备允许当前机器操作（目标设备为 `allow_all`，或目标设备 ACL 白名单包含本机 Key）。只要目标设备允许，就可以直接用设备名称、主机名、备注或 `key_id` 发起调用，无需再复制目标设备的明文 Device Key：

```bash
agentlink devices                              # 查看同账号设备、在线状态与 ACL 是否允许
agentlink exec --target 构建机 --cmd "uptime"   # 按备注 / 主机名 / key_id 指定目标
agentlink exec --cmd "df -h"                   # 仅一台在线且允许的机器时自动选择
agentlink status --target 构建机                # 查看该目标在线状态
```

ACL 白名单仍严格生效：目标设备未允许当前调用端时，列表会标记为「未授权」，调用会被客户端与服务端同时拒绝。MCP 同样支持 `target` 参数与 `agentlink_devices` 工具，`--target` 可省略。

### 自动更新与安装

- 后台守护进程默认开启自动更新（`auto_update = true`），定期检查控制面 `download_links.version`，自动下载并校验新版本（HTTPS、文件格式、可执行版本号），由独立更新助手替换程序文件并重启服务；`agentlink update --auto off` 可关闭，`agentlink update --check` 仅检查不安装。
- 更新过程会先停止旧版守护进程（包括旧安装路径残留的 `agentlink run` 进程）再替换文件，下一次启动自动清理 `*.old.exe` 备份；守护进程使用单实例文件锁，避免新旧版本同时运行冲突。
- Windows 安装器默认安装到当前用户可写目录 `%LOCALAPPDATA%\Programs\AgentLink`，无需每次更新提权；安装/升级时会自动终止旧版进程、迁移并清理旧版 `C:\Program Files\AgentLink` 与冲突 PATH 项，因此重装不会再残留旧版本。

### 接入 AI 客户端（MCP）与 Agent Skill

- 本机已安装并 `agentlink setup` 后，可在支持 MCP 的客户端中添加 stdio 服务：命令 `agentlink`，参数 `["mcp", "--target", "<目标设备名称或 Key>"]`；`--target` 可省略（默认使用 `AGENTLINK_TARGET`，仅一台在线且允许的机器时自动选择），`--server` 覆盖服务端地址。
- MCP 提供四个工具：`agentlink_exec`（执行命令，返回退出码、stdout、stderr）、`agentlink_status`（设备在线/ACL 状态）、`agentlink_terminals`（列出可用终端）、`agentlink_devices`（列出同账号允许操作的设备）。`exec/status/terminals` 均支持可选 `target` 参数；在 ACL 白名单模式下使用本机身份自动签名。
- 使用文档见 `/#/docs`，可下载的 Agent Skill 位于 [`web/assets/agentlink-skill.md`](web/assets/agentlink-skill.md)（部署后为 `/assets/agentlink-skill.md`）。Skill 包含安装绑定、同账号设备发现、CLI / MCP / HTTP 详细用法、ACL 与错误恢复、自动更新及典型示例；将 Skill 交给 Agent 后，它可按 CLI → MCP → HTTP 的顺序选择可用方式。

---

## 环境变量

| 变量 | 默认值 | 说明 |
| :--- | :--- | :--- |
| `PORT` | `8080` | 控制面监听端口 |
| `AGENTLINK_DATA_DIR` | `data` | SQLite 数据库与头像存储目录 |
| `AGENTLINK_WEB_DIR` | 自动探测 `web/` | 前端静态文件目录 |
| `AGENTLINK_PUBLIC_URL` | `http://127.0.0.1:<PORT>` | 对外访问地址（用于生成 OAuth 回调默认地址） |
| `AGENTLINK_MASTER_KEY` | 开发默认值 | 生产必须修改：用于加密 OAuth Client Secret 等敏感配置 |
| `AGENTLINK_COOKIE_SECURE` | `0` | 置 `1` 强制 Cookie 带 `Secure`（HTTPS 部署时开启） |
| `AGENTLINK_ALLOW_PRIVATE_PROBE` | 未设置 | 仅本地开发：允许公网入口探测访问 127.0.0.1 / 内网地址（生产保持关闭） |
| `AGENTLINK_HOME`（CLI） | 系统配置目录/agentlink | CLI 配置、密钥、日志目录 |
| `AGENTLINK_AUTO_UPDATE`（CLI） | 未设置 | 置 `0`/`false` 可在本次运行中临时禁用后台自动更新（不修改配置文件） |
| `AGENTLINK_UPDATE_INITIAL_SECS` / `AGENTLINK_UPDATE_INTERVAL_SECS`（CLI） | `120` / `21600` | 守护进程首次检查更新延迟与检查周期（秒） |
| `AGENTLINK_DEVICE_TYPE` / `AGENTLINK_GPU_NAME`（CLI） | 自动检测 | 手动覆盖设备类型 / GPU 名称 |

---

## 安全与加密设计

1. **设备身份**：`agentlink setup` 在本地生成 Ed25519 身份密钥对与 X25519 加密密钥对，只上报公钥；私钥仅保存在本机配置文件中（Unix 权限 `600`）。
2. **加密 WebSocket 通道**：设备与网关以 `X25519(device_box_secret, server_ephemeral_pub)` 协商，`HKDF-SHA256(salt=session_id, info="agentlink-ws-v1")` 派生会话密钥；上下行各自维护 64 位递增计数器，作为 ChaCha20-Poly1305 96 位 nonce 的后 8 字节，任何跳号或重放都会终止连接。
3. **Shell 执行**：`/api/v1/agent/exec` 校验 Key、账号状态与 ACL 后，经加密通道向目标设备下发 `exec_req`；设备本地通过 `cmd /C`（Windows）或 `sh -c`（Unix）执行，支持 `cwd`、自定义 `env` 与超时强杀。
4. **交互 PTY**：Web Terminal 与 Agent PTY 会话经同一加密通道转发 `pty_open / pty_input / pty_resize / pty_close` 与 `pty_data / pty_exit`；设备端使用 `portable-pty`（Windows ConPTY / Unix PTY）。
5. **本地优先日志**：Shell、ACL、中继与系统事件写入设备本地 `logs/*.log`；控制台查看时由设备经加密通道实时读取并分页返回，平台不持久化全量 Shell 输出。
6. **中继能力边界**：当前版本的中继注册、心跳、地图与贡献统计仅展示节点自报信息；**不承载真实中继数据转发**，也不参与远程命令传输。
7. **ACL 签名挑战**：白名单模式下，调用端使用设备 Ed25519 私钥签署 `"<unix秒>:<随机nonce>"`，网关校验 5 分钟时间窗口、nonce 不可复用以及白名单归属。

协议细节见 [`docs/PROTOCOL.md`](./docs/PROTOCOL.md)。

---

## 开发与测试

```bash
# 编译检查（Windows 使用 scripts\cargo-msvc.bat 代替 cargo）
cargo check -p agentlink-server -p agentlink-cli

# 本地启动（自测公网入口探测时可加 AGENTLINK_ALLOW_PRIVATE_PROBE=1）
PORT=8080 ./target/debug/agentlink-server

# 端到端冒烟测试（60 项断言，仅在独立测试库上运行）
AL_ADMIN_EMAIL=你测试库的管理员邮箱 AL_ADMIN_PASSWORD=对应密码 python scripts/smoke_test.py
```

前端为原生 ES2020 + CSS 变量，无打包步骤：修改 `web/` 后刷新浏览器即可；本地管理面板源码位于 `cli/src/panel.html`，修改后重新编译 CLI 生效。

---

## 实现说明与生产部署建议

- **存储**：默认使用 SQLite（WAL、外键、参数化查询）承载业务表；设计文档中的 PostgreSQL / Redis 可作为水平扩展替换项。
- **信令与数据面**：设备、终端与远程执行当前统一经控制面加密 WebSocket 网关转发；NAT 判断、LAN `/24` 同网段检测、单方公网入口服务端安全探测、就近 Top-3 中继推荐与拥挤度避让均已实现。跨公网 UDP 打洞（ICE/QUIC）与独立中继数据面转发为后续演进方向。
- **生产上线**：请部署在 HTTPS 反向代理之后，设置高强度 `AGENTLINK_MASTER_KEY`，通过 `AGENTLINK_ADMIN_*` 显式创建第一位管理员（系统没有默认账号/默认密码），保持 `AGENTLINK_ALLOW_PRIVATE_PROBE` 关闭，并按需配置 OAuth 回调地址。

---

## 文档

- [产品与技术设计文档](./Agentlink%20产品与技术设计文档.md)
- [加密通道、API 与路由协议](./docs/PROTOCOL.md)
- [管理员操作手册](./docs/ADMIN.md)
- [使用文档（在线）](https://agentlink.mrcwoods.com/#/docs) · [AgentLink Agent Skill](./web/assets/agentlink-skill.md)
- [部署与运维](./docs/DEPLOYMENT.md)

## License

GNU Affero General Public License v3.0 (AGPL-3.0) © MrWoods1692 — 详见 [`LICENSE`](./LICENSE)。
