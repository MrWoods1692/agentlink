# AgentLink 部署与运维

生产站点：<https://agentlink.mrcwoods.com>（Cloudflare → Nginx TLS → AgentLink 控制面）

## 1. 生产环境架构

| 组件 | 路径 / 配置 | 说明 |
| :--- | :--- | :--- |
| 控制面 + 官网 | `/opt/agentlink/bin/agentlink-server`，systemd `agentlink-server` | 监听 `127.0.0.1:8080`，由 Nginx 反向代理；数据在 `/opt/agentlink/data` |
| 环境变量 | `/etc/agentlink/server.env`（`0600`） | `PORT`、`AGENTLINK_BIND_ADDR`、`AGENTLINK_PUBLIC_URL`、`AGENTLINK_MASTER_KEY`、`AGENTLINK_COOKIE_SECURE=1` |
| Nginx | `/etc/nginx/sites-available/agentlink` | 80 / 443 双协议反代，443 使用 Cloudflare Origin 证书；支持 WebSocket Upgrade；`/etc/ssl/agentlink/` 存放证书与私钥 |
| 首节点（中继 + 设备守护） | `/opt/agentlink/bin/agentlink`，systemd `agentlink-node` | `AGENTLINK_HOME=/opt/agentlink/node`，归属管理员 `mrcwoods`，中继节点名「AgentLink 香港首节点」 |
| 官网本地下载 | `/opt/agentlink/web/download/` | 例如 `agentlink-x86_64-unknown-linux-gnu`，对应 `https://agentlink.mrcwoods.com/download/<文件名>` |
| 自动部署构建目录 | `/opt/agentlink/repo` | GitHub Actions 触发 `scripts/deploy-server.sh` 时拉取并增量构建 |

Cloudflare 建议配置：
- SSL/TLS 模式：**Full (strict)**（源站使用 Cloudflare Origin 证书）。
- 为 `/api/*`、`/ws/*`、`/api/v1/agent/pty`、`/download/*` 关闭浏览器完整性检查 / Bot Fight 挑战，避免 CLI 等非浏览器客户端被 Managed Challenge 拦截（浏览器访问官网不受影响）。
- WebSocket 默认支持，无需额外开关。

## 2. GitHub Actions 工作流

| 工作流 | 触发 | 作用 |
| :--- | :--- | :--- |
| `.github/workflows/ci.yml` | push / PR 到 `main` | `cargo check --workspace --locked`、前端与本地面板 JS 语法检查 |
| `.github/workflows/release.yml` | 推送 `v*` 标签（如 `v1.0.0`） | 构建 CLI（Linux x64 / arm64、Windows x64；macOS 产物需账号开通 macOS runner 后可在矩阵中恢复 `macos-15` / `macos-15-intel`），自动创建 GitHub Release 并上传二进制 |
| `.github/workflows/deploy.yml` | push 到 `main` 或手动触发 | 通过 SSH 登录服务器执行受限部署命令（拉取最新 `main`、构建、原子替换二进制与静态资源、重启服务） |

### 2.1 发布新版本 CLI

```bash
git tag v1.0.2
git push origin v1.0.2
```

GitHub Release 会生成以下资产（官网「下载」页与 `site_settings.download_links` 使用同一命名）：

- `agentlink-x86_64-unknown-linux-gnu`
- `agentlink-aarch64-unknown-linux-gnu`
- `agentlink-x86_64-pc-windows-msvc.exe`（便携版，`agentlink update` 自更新使用）
- `AgentLink-Setup-<版本>-x64.exe`（Inno Setup 生成的 Windows 可视化安装器，官网 Windows 卡片默认下载此项）

安装器由 `installer/agentlink.iss` 定义，CI 在 Windows runner 上用 Inno Setup 6 编译；安装时可选加入 PATH、创建桌面快捷方式、完成后运行初始化向导，卸载会自动移除 PATH 条目。

macOS 版本可在本地 `cargo build --release -p agentlink-cli` 构建（暂未在 CI 中发布，因当前 GitHub 账号的 macOS runner 不可用）。

### 2.2 开启自动部署（需在 GitHub 仓库配置 3 个 Secrets）

进入 GitHub 仓库 **Settings → Secrets and variables → Actions → New repository secret**：

| Secret | 值 |
| :--- | :--- |
| `DEPLOY_HOST` | `38.76.201.167` |
| `DEPLOY_USER` | `root` |
| `DEPLOY_SSH_KEY` | 专用部署私钥（本机生成于 `target/deploy/ci_deploy_key`，对应公钥已写入服务器 `~/.ssh/authorized_keys` 并限制为仅可执行部署脚本） |

未配置这些 Secrets 时，`deploy.yml` 会输出提示并安全跳过，不会报错。

### 2.3 手动部署

```bash
# 在服务器上（或通过 SSH 以 root 执行）
agentlink-deploy.sh
# 等价于 /usr/local/bin/agentlink-deploy.sh，日志输出 DEPLOY_OK <commit>
```

### 2.4 部署密钥说明

- 部署私钥保存在仓库工作区外的本地文件 `target/deploy/ci_deploy_key`（不提交到 Git），仅用于 GitHub Actions 调用服务器上的 `agentlink-deploy.sh`。
- 服务器 `authorized_keys` 中该公钥带 `restrict,command="/usr/local/bin/agentlink-deploy.sh"`，无法获得交互式 Shell。
- 如密钥泄露：从服务器 `~/.ssh/authorized_keys` 删除对应行，并在 GitHub Secrets 中替换为新私钥即可。

## 3. 常用运维命令

```bash
systemctl status agentlink-server agentlink-node nginx
journalctl -u agentlink-server -n 100 --no-follow
journalctl -u agentlink-node -n 100 --no-follow
nginx -t && systemctl reload nginx
sqlite3 /opt/agentlink/data/agentlink.db ".tables"
```

### ACL 接口排障

`GET /api/v1/keys/{id}/acl` 与 `PUT` 接口由控制面直接处理，不依赖设备在线。未登录时应返回 JSON `401`，而不是 Nginx `502`。
若所有 ACL 请求均返回 502，请依次检查：

```bash
systemctl status agentlink-server nginx --no-pager
journalctl -u agentlink-server -n 100 --no-pager
curl -i http://127.0.0.1:8080/api/v1/keys/example/acl
nginx -t
tail -n 100 /var/log/nginx/error.log
```

本机请求应得到 JSON `401`；若正常而公网为 502，检查 Nginx 的 `proxy_pass`、`proxy_http_version` 与 WebSocket Upgrade 配置，以及 Cloudflare 是否对 `/api/*` 开启了挑战。服务端内部错误会以 JSON `500` 返回通用提示，详细原因仅写入服务端日志。

## 4. 管理员账号

- 正式管理员：用户名 `mrcwoods`（亦可用邮箱 `mail@mrcwoods.com` 登录），角色 `superadmin`。
- 系统不再创建默认管理员或示例数据；旧版本中脚手架管理员 `admin@agentlink.dev`、示例贡献者、示例节点/流量与示例公告会在服务启动时执行一次清理迁移后删除。
- 新环境首次部署需显式设置 `AGENTLINK_ADMIN_USERNAME` / `AGENTLINK_ADMIN_EMAIL` / `AGENTLINK_ADMIN_PASSWORD` 创建第一位管理员；三者缺一不可，且不会覆盖已存在的账号。
- 节点归属：首节点 Device Key 与中继节点均属于 `mrcwoods`。
