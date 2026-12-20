<p align="left">
  <img src="../web/assets/logo.svg" width="64" height="64" alt="AgentLink Logo">
</p>

# AgentLink 管理员操作手册

本文档面向站点管理员与超级管理员，说明管理后台的入口、初始凭证、各模块操作步骤、安全策略与常见问题。普通用户安装与使用说明请阅读项目根目录 [`README.md`](../README.md)，协议与接口细节见 [`PROTOCOL.md`](./PROTOCOL.md)。

---

## 1. 角色与权限模型

AgentLink 有两套互相独立的属性：

| 属性 | 取值 | 作用 |
| :--- | :--- | :--- |
| **角色** `role` | `user` / `admin` / `superadmin` | 控制是否可进入管理后台及可执行的管理操作 |
| **用户类型** `user_type` | 可在后台动态维护，如普通用户 / 核心贡献者 / 受限观察 / 管理员 | 控制业务配额：API 速率、单次 Shell 超时、是否允许贡献中继、管理员无限制策略 |

权限边界：

| 操作 | `admin` | `superadmin` |
| :--- | :--- | :--- |
| 查看概览、用户、公告、页面 CMS、用户类型、中继节点、审计日志 | ✅ | ✅ |
| 封禁 / 解封 / 踢下线用户、调整用户类型、强制解绑异常 Key | ✅（不能封禁超级管理员；管理员账号仅超级管理员可封禁） | ✅（不能封禁超级管理员，也不能封禁自己） |
| 保存全站基础配置、邮箱白名单、下载链接、页面 CMS、公告 | ✅ | ✅ |
| 调整用户角色（`user / admin / superadmin`）、新增/修改/删除用户类型 | ❌ | ✅ |
| 审核注册申请（通过 / 驳回） | ✅ | ✅ |
| 修改 OAuth（GitHub / LinuxDo）Client Secret 与回调地址 | ❌（界面只读） | ✅ |

- 初始账号为 `superadmin` + 管理员用户类型。
- 系统禁止撤销最后一个超级管理员；`free` 与 `admin` 两个内置用户类型不可删除；仍被用户使用的用户类型不可删除。
- 设备数量对**所有**用户类型均不设上限。

---

## 2. 进入管理后台

1. 使用管理员账号登录官网：<http://127.0.0.1:8080/#/login>
2. 登录后点击左下角侧栏的「管理后台」，或直接访问 `/#/admin`（默认进入概览）。
3. 后台左侧导航包含 9 个模块：概览、用户管理、注册审批、公告管理、站点配置、页面 CMS、用户类型、中继节点、审计日志。

### 2.1 创建第一位管理员（显式配置，无默认账号）

系统**不会**自动创建管理员，也不会写入演示用户、示例中继节点、示例流量或示例公告。所有业务数据都必须来自真实注册、真实设备心跳与管理员操作。

首次部署时，在启动服务前显式设置以下三个环境变量，三者必须同时提供：

```bash
AGENTLINK_ADMIN_USERNAME=mrcwoods
AGENTLINK_ADMIN_EMAIL=mail@example.com
AGENTLINK_ADMIN_PASSWORD='你的强密码'
```

服务启动时会检查：若不存在相同邮箱或用户名的账号，则创建 `superadmin` + 管理员用户类型的账号；若已存在则跳过，不会覆盖任何现有账号。密码必须满足站点密码策略（10–64 位、至少 3 类字符、非常见弱密码/连续序列、不含邮箱前缀）。日志只记录创建动作，不会打印密码。

如果启动时没有设置这些变量，可以通过官网提交注册申请，由管理员在「注册审批」中通过后再在「用户管理 → 详情」中提升角色；若数据库中尚无任何管理员，可临时设置上述环境变量后重启服务创建。

**安全操作**：请不要把管理员密码写入仓库或提交到 Git。设置后请将密码保存在离线密码管理器中，并按需在「账号与安全」中修改；修改后其他会话全部失效。

> 如需从零重置初始化数据：停止服务后删除 `data/` 目录（默认 SQLite 库与头像），重新启动即可。该操作会丢失全部用户、Key、中继与配置数据，仅建议在开发环境使用。若仍需第一位管理员，请重新设置 `AGENTLINK_ADMIN_*`。

---

## 3. 概览

「管理后台 → 概览」展示全站运行概况：

- **全站用户**：用户总数、封禁人数、管理员人数。
- **设备 Key**：已绑定 Key / Key 总数、当前在线设备数。
- **在线中继节点**：在线总数、官方节点数、社区节点数、实时汇总带宽（Mbps）。
- **近 14 天转发流量趋势**：每日原始转发流量（柱）与有效转发流量（渐变柱 + 数值）。
- **最近审计事件**：最新 12 条管理员或安全关键操作，可点击「全部」跳转审计日志。
- **待审批申请**：存在待审核的注册申请时，概览会显示待审批数量，点击即可进入「注册审批」。

### 3.1 注册审批

AgentLink 采用申请制注册：新用户在官网提交注册申请（邮箱、昵称、密码、可选申请说明）后不会立即创建账号，也无法登录；需要管理员在「管理后台 → 注册审批」中审核。

- **待审批**：列表默认只显示待审批的申请，可搜索邮箱 / 昵称，或切换查看已通过 / 已驳回 / 全部。
- **通过**：点击「通过」并确认后，系统为该邮箱创建正式账号，申请人使用申请时设置的密码即可登录；同一邮箱存在待审批申请时不可重复提交，已处理的申请不可重复审批。
- **驳回**：点击「驳回」，可填写仅管理员可见的驳回说明；被驳回的申请不会创建账号。
- **每日上限**：站点配置中的「每日注册人数上限」按自然日（UTC）统计审批通过的账号数量，设为 0 表示不限制；达到上限后审批会返回 `429 DAILY_REGISTRATION_LIMIT`。
- **接口**：`GET /api/v1/admin/registrations?status=pending|approved|rejected&q=&page=&per_page=`、`POST /api/v1/admin/registrations/{id}/approve`（body 可选 `{"user_type_id": 1}`）、`POST /api/v1/admin/registrations/{id}/reject`（body `{"note": "..."}`）。

---

## 4. 用户管理

进入「管理后台 → 用户管理」。

### 4.1 检索用户

支持按昵称 / 邮箱模糊搜索，按状态（全部 / 正常 / 已封禁）与用户类型过滤；列表分页每页 20 条。

列表列：用户（昵称、邮箱、角色徽章）、类型 / 角色、状态（正常 / 已封禁及解封期限）、Key / 中继数量、注册时间、操作。

### 4.2 查看用户详情

点击「详情」打开抽屉弹窗，包含：

- 基础资料：ID、主邮箱、简介、注册时间、已绑定邮箱（含主邮箱标记）、已绑定第三方账号（GitHub / LinuxDo 用户名）。
- 策略调整区：切换用户类型；超级管理员可切换角色（普通用户 / 管理员 / 超级管理员）。
- 快捷处置：封禁账号 / 解封账号 / 强制踢下线。
- 该用户的 Key 与设备列表：可对已绑定设备执行「强制解绑」。
- 该用户的中继节点列表：可对在线/离线节点执行「停用」。
- 近期安全事件：该用户作为操作者或被操作目标的最新 30 条审计记录。

### 4.3 封禁用户与解封引导

封禁的入口：用户列表行内「封禁」或用户详情内「封禁账号」。

1. 填写**封禁原因**（可选，会展示给被封禁用户，最多 200 字）。
2. 选择**封禁期限**（可选）：
   - 留空 = 永久封禁（直到管理员手动解封）。
   - 选择具体时间 = 到期后自动解除封禁（用户下次登录或访问接口时自动恢复为正常状态）。
   - 截止时间必须晚于当前时间。
3. 点击「确认封禁」。

**封禁后的即时效果：**

- 该用户所有 Web 登录会话被标记吊销；下一次访问任需登录接口时返回 `403 ACCOUNT_BANNED`，响应与网站弹窗中展示管理员联系邮箱。
- 该用户名下所有在线设备连接立即被服务端断开（发送踢下线帧），设备状态置为离线；中继节点同步下线。
- 该用户所有进行中的 Web Terminal 会话被关闭。
- CLI 守护进程重连时收到 `403 ACCOUNT_BANNED`，在终端打印中文封禁提示与管理员邮箱，并进入低频重试（每 5 分钟），不会刷屏。
- 官方 Agent API 返回 `403 ACCOUNT_BANNED`，并附带 `admin_email`、`reason`、`banned_until` 字段，便于 AI Agent 提示用户联系管理员。

**解封**：在用户列表或详情点击「解封」，账号恢复 `active`，状态字段清空；被封禁前的旧登录会话保持失效，用户需重新登录。

**解封引导中的管理员邮箱**来自「站点配置 → 管理员联系邮箱（`admin_contact_email`）」。修改后，封禁弹窗、CLI 提示、API 错误响应与页脚会实时使用新邮箱。

### 4.4 强制踢下线

「踢下线」会吊销该用户全部 Web 会话、断开其全部在线设备与终端会话。适用于账号疑似泄露、需要强制重新登录等场景。与封禁不同，踢下线不会修改账号状态，用户可立即重新登录。

### 4.5 调整用户类型与角色

- **用户类型**：普通管理员即可调整；决定该用户的 API 速率上限、Shell 超时上限、是否允许贡献中继。若类型设置 `is_admin_unlimited=1` 或用户角色为管理员/超级管理员，则 API 速率与单次超时不受限制。
- **角色**：仅超级管理员可调整。可在普通用户、管理员、超级管理员间切换；最后一个超级管理员不可被降级。
- 如需将某人设为管理员：先让他正常注册成为普通用户，再由超级管理员在「用户详情 → 角色」中改为 `admin` 或 `superadmin`。

### 4.6 强制解绑异常 Key

当某台设备失联、机器重装或怀疑 Key 被非预期设备占用时，在用户详情 → Key 列表中点击「强制解绑」：原设备连接被踢下线，设备记录删除，Key 状态恢复为未绑定，可重新在目标机器上 `agentlink setup` 绑定。平台侧不提供查看明文 Key 的能力；如 Key 泄露，请让用户在控制台自行「重置 Key」。

---

## 5. 公告管理

进入「管理后台 → 公告管理」。公告用于平台通知、版本更新、维护通知、中继动态与安全提醒。

### 5.1 新建 / 编辑公告

点击「新建公告」或列表行内「编辑」，填写：

| 字段 | 说明 |
| :--- | :--- |
| 标题 | 最多 120 字，必填 |
| 公告类型 | 系统公告 / 版本更新 / 维护通知 / 中继动态 / 安全提醒 |
| 重要级别 | 普通（`info`）/ 重要（`important`）/ 紧急（`urgent`）；重要与紧急会计入控制台未读角标、网站顶部弹窗与 CLI `status` 摘要 |
| 正文（Markdown） | 支持标题、列表、加粗、行内代码、代码块、链接；服务端入库时转义 HTML 并按前端安全方式渲染，防止 XSS |
| 展示位置 | 官网顶部横幅、控制台通知中心、登录后弹窗（重要/紧急）、CLI 心跳摘要（可多选） |
| 定向范围 | 全站可见（`all`）/ 仅登录用户（`authenticated`）/ 指定用户类型（`user_type`） |
| 开始展示时间 | 留空立即生效；用于定时上线 |
| 自动过期下线时间 | 留空长期有效；到期自动从所有端下线 |
| 发布状态 | 立即发布 / 保存草稿 |
| 置顶 | 在列表与公开公告中优先展示 |

保存后，列表可执行「发布 / 撤回 / 编辑 / 删除」。撤回（`revoked`）后公开端立即不可见；删除不可恢复，同时清理已读记录。

### 5.2 用户侧呈现

- 官网首页公告横幅取最新一条 `placements` 含 `banner` 的已发布公告。
- 控制台「公告」页展示所有可见已发布公告；可手动「标记为已读」。重要/紧急未读公告会在侧栏与铃铛显示提醒。
- 公告正文中的 HTML 标签会被转义为文本，不会作为脚本执行。

---

## 6. 站点配置

进入「管理后台 → 站点配置」。保存后写入配置并刷新 `config_version`，前端下一次请求直接获取到新配置（热生效，无需重启服务）。敏感字段仅脱敏回显（`••••••••`），不返回明文；留空或保持脱敏占位提交时不会覆盖已存密钥。

### 6.1 全站基础信息与品牌（管理员可改）

| 字段 | 说明 |
| :--- | :--- |
| 站点名称 `site_name` | 顶部品牌、页脚、页面标题默认值 |
| 管理员联系邮箱 `admin_contact_email` | 封禁提示、API 错误、本地面板中展示；须为合法邮箱 |
| 站点标语 `site_tagline` | 页脚与首页副文案 |
| SEO 标题 / 关键词 / 描述 | 写入首页 `<title>` 与 `meta` |
| 品牌 Logo URL / Favicon URL | 预留配置项；当前站点使用内置 `web/assets/logo.svg` 图标 |
| 开放注册申请 | 关闭后注册申请接口返回 `403 REGISTER_DISABLED`，注册页提示暂未开放 |
| 启用滑块人机验证 | 关闭后注册申请与登录不再要求滑块（不建议在生产关闭） |
| 知名邮箱白名单 | 每行或用逗号分隔域名，如 `gmail.com`、`qq.com`、`163.com`；提交注册申请时校验，并内置临时邮箱黑名单 |
| CLI 下载地址与版本 | 后台全表单可视化配置：版本号、Windows 安装器（x64/arm64）、各平台便携版地址，以及网盘/备用线路列表（名称、链接、备注）；无需编辑 JSON。对应键为 `version`、`windows_x64`（CLI 自更新使用的便携版）、`windows_arm64`、`windows_installer_x64`、`windows_installer_arm64`、`macos_intel`、`macos_arm64`、`linux_x64`、`linux_arm64`、`mirrors`（留空则前台不展示网盘区块） |

### 6.2 OAuth 第三方登录（仅超级管理员可改）

支持 GitHub 与 LinuxDo 两个提供商，配置项相同：

- 启用开关、`Client ID`、`Client Secret`、`Scope`、`Authorize URL`、`Token URL`、`UserInfo URL`、`Redirect URI`。
- 默认回调地址（页面提供点击复制）：
  - GitHub：`{站点公网地址}/api/v1/auth/oauth/github/callback`
  - LinuxDo：`{站点公网地址}/api/v1/auth/oauth/linuxdo/callback`
- `AGENTLINK_PUBLIC_URL` 应与浏览器实际访问的公网地址一致；如逆向代理改写了域名，建议在此手动填写完整回调地址。
- 默认端点：
  - GitHub：`https://github.com/login/oauth/authorize`、`https://github.com/login/oauth/access_token`、`https://api.github.com/user`，Scope `read:user user:email`。
  - LinuxDo：`https://connect.linux.do/oauth2/authorize`、`https://connect.linux.do/oauth2/token`、`https://connect.linux.do/api/user`，Scope `read`。
- 启用后登录 / 注册页自动显示第三方登录按钮；用户在「账号与安全」中可绑定或解绑（账号至少保留一种可用登录方式；同一第三方账号只能绑定一个平台用户；已存在的未绑定邮箱会自动关联）。
- 首次使用第三方登录不会自动创建账号：未注册用户需先在官网提交注册申请，审核通过并登录后，再在「账号与安全」中绑定第三方账号。

> 安全：OAuth Client Secret 使用 `AGENTLINK_MASTER_KEY` 派生的 AES-256-GCM 密钥加密后存入 `site_settings`。**生产环境必须修改 `AGENTLINK_MASTER_KEY` 并妥善保管**；更换主密钥后旧密文将无法解密，需要重新填写 OAuth Secret。

---

## 7. 页面 CMS

进入「管理后台 → 页面 CMS」。用于在不发版的情况下可视化修改官网各页面的文案与配置。

- 页面 slug：`home`、`download`、`relay`、`auth`、`legal`（历史数据中若存在其他 slug 也会列出）。
- 每个页面的内容是一个 JSON 对象：键为区块名（如 `home` 包含 `hero / bento / routing / pricing / faq / footer`；`download` 包含 `download`；`relay` 包含 `intro`；`auth` 包含 `login / register`；`legal` 包含 `terms / privacy / rules`），值为该区块的配置对象。
- 右上角显示最后更新时间；保存后立即生效，不设置草稿、版本号、历史记录或回滚。

**可视化编辑界面：**

1. **左侧「页面区块」**：列出当前页面的所有区块，点击即可切换编辑对象。
2. **中间编辑区**：按字段类型自动生成表单——文本框、多行文本、Markdown 正文、下拉选项、颜色选择、字符串列表、可增删的对象卡片列表（如能力卡片、路由步骤、FAQ、链接、命令示例）。增删条目后即时重排，无需手写 JSON。
3. **右侧「结构预览」**：随输入实时更新，显示当前区块的标题、副标题、统计标签、卡片/步骤/FAQ 条目和 Markdown 正文摘要；下方提供线上页面预览入口。
4. **「高级 JSON」切换**：保留完整 JSON 编辑视图，可切换回可视化；中间表单的修改会同步到 JSON，JSON 改动在切回或保存时校验。

**编辑流程：**

1. 选择页面与区块，在中间表单中直接修改字段；列表项可点「添加一条 / 添加一项」或右侧垃圾桶按钮增删。
2. 点击「保存」：当前全部区块内容立即写入线上配置，公开接口同步返回新内容，页面缓存自动刷新。
3. 点击「重新加载」丢弃本地未保存修改；移动端三栏自动堆叠，区块切换为横向标签。

页面 CMS 不再保留草稿、版本号或历史回滚；如需恢复旧内容，请先复制原配置再手动改回。

**安全说明**：页面 JSON 中如出现 `<script`、`javascript:`、`onerror=`、`onload=` 等危险片段，服务端会转义相关尖括号；前端渲染页面配置时始终按纯文本转义，公告与法律页 Markdown 也经过转义后渲染。

**常见字段格式参考：**

- `home.hero`：`badge`、`title`、`subtitle`、`primary_cta`、`secondary_cta`、`stats`（统计项标签数组，可视化中逐项增删）。
- `home.bento.items[]`：`icon`（下拉：`rust|terminal|lock|log|monitor|globe`）、`title`、`desc`、`accent`（下拉：`cyan|indigo|emerald|amber|sky|rose`）。
- `home.routing.steps[]`：`key`、`title`、`desc`、`latency`、`color`（颜色选择器 + 十六进制输入同步）。
- `home.pricing`：`title`、`price`、`price_note`、`subtitle`、`features[]`、`cta`。
- `home.faq.items[]`：`q`、`a`。
- `home.footer`：`copyright`、`description`、`links[{label,href}]`。
- `download.download`：`title`、`subtitle`、`steps[]`、`sha256_note`、`commands[{label,cmd}]`。
- `relay.intro`：`title`、`subtitle`、`rules[{title,desc}]`。
- `legal.{terms,privacy,rules}`：`title`、`updated`、`body_md`（Markdown 正文，大文本域编辑）。

---

## 8. 用户类型

进入「管理后台 → 用户类型」（仅超级管理员可增删改，其他管理员只读）。

- **类型标识 `code`**：小写字母/数字/下划线，创建后不可修改；`free` 与 `admin` 内置不可删除。
- **显示名称**：最长 32 字。
- **API 速率上限**（次/分钟）：0 表示不限制；按用户维度滑动窗口限流，超出返回 `429 RATE_LIMITED`。
- **单次 Shell 超时**（秒）：`agentlink exec` 单次命令最长执行时间上限，请求超时会被截断到该值；管理员角色/管理员无限制类型不受上限约束（最高 3600 秒）。
- **允许中继贡献**：关闭后该类型用户无法开启或保持中继节点（`agentlink relay enable` 心跳会收到 `403 RELAY_NOT_ALLOWED`）。
- **管理员无限制策略**：用于管理员类型，跳过速率与超时限制。

> 修改用户类型后，新限制在下一次 API 调用/命令执行时生效；删除类型前需先把该类型下的用户改到其他类型。

---

## 9. 中继节点

进入「管理后台 → 中继节点」。列表展示全部官方与社区节点：

- 节点名称、ID、类型（官方 / 社区）与归属用户昵称/邮箱、脱敏地区、带宽上限 / 实时速率、拥挤度、区域稀缺系数 / 稳定性系数、累计转发、状态（在线 / 离线 / 已停用）。
- 操作：
  - **停用**：将节点状态置为 `disabled`，立即从公开地图与推荐中移除，客户端心跳失败并写入错误；用户重新配置可再启用。
  - **启用**：社区节点在该设备在线时恢复 `online`，否则为 `offline`。
  - **删除**：物理删除节点及其历史流量/贡献值记录，不可恢复；若该节点仍绑定设备，设备心跳会重新创建新节点。
- 官方节点在首次启动时以城市中心坐标种子写入，可在控制台创建新的官方节点或停用空置区域节点。
- 节点仅保存城市级地理位置（基于 IP 的确定性映射到城市中心坐标），不展示真实 IP 与精确地址。

排查建议：

- 用户反馈「开启中继后地图看不到」：检查该用户类型是否允许中继贡献、守护进程是否在线、`agentlink relay status` 是否显示心跳成功、节点是否被停用。
- 用户反馈贡献值不增长：确认有真实转发字节上报、同账号 Key 互传流量会被剔除、节点是否长期离线导致稳定性系数偏低。

---

## 10. 审计日志

进入「管理后台 → 审计日志」，记录并展示最近 150 条（过滤后），可按 action 关键字筛选（如 `admin.`、`user.`、`key.`、`acl.`、`relay.`、`auth.`、`account.`、`device.`）。

每条包含：时间、操作者（昵称 / 邮箱 / 用户 ID 或系统）、Action、目标类型与 ID、IP、详情 JSON。

常见事件：

| 事件 | 说明 |
| :--- | :--- |
| `user.register_requested` / `admin.registration_approved` / `admin.registration_rejected` | 注册申请提交、管理员通过 / 驳回 |
| `auth.login_failed` / `account.*` / `oauth.bind` / `oauth.unbind` | 登录失败、资料 / 邮箱 / 密码与第三方绑定等账号安全事件（`account.profile_updated`、`account.primary_email_changed`、`account.email_removed`、`account.password_changed`、`account.avatar_updated`） |
| `admin.user_ban` / `admin.user_unban` / `admin.user_kick` / `admin.user_type_changed` / `admin.role_changed` / `admin.key_unbind` | 用户处置与权限调整 |
| `admin.settings_updated` | 站点配置修改 |
| `admin.page_saved` | CMS 页面配置保存 |
| `admin.announcement_created` / `admin.announcement_updated` / `admin.announcement_status` / `admin.announcement_deleted` | 公告增删改与上下线 |
| `admin.user_type_created` / `admin.user_type_updated` / `admin.user_type_deleted` | 用户类型维护 |
| `key.create` / `key.reset` / `key.unbind` / `key.delete` / `key.acl_update` | Key 生命周期与 ACL 变更 |
| `device.bind` / `device.online` / `device.offline` / `device.public_endpoint_verify` | 设备接入与公网入口验证 |
| `acl.denied` | 调用被 ACL 拒绝，含调用端 Key 与目标 Key |
| `agent.exec` / `agent.pty_open` / `agent.pty_close` | 远程执行与终端会话（仅记录路由、耗时、退出码、命令字节数等元数据，不记录 Shell 输出） |
| `relay.join` / `relay.rename` / `admin.relay_disabled` / `admin.relay_enabled` / `admin.relay_deleted` | 中继节点加入、改名、停用、启用与删除 |

> 审计日志不做自动清理，生产环境请按合规要求定期归档或清理数据库中的 `audit_logs` 表。

---

## 11. 服务部署与安全清单

- **生产主密钥**：启动前设置高强度随机值 `AGENTLINK_MASTER_KEY`（如 32 字节以上随机串），并离线备份；更换后需重新填写 OAuth Secret。
- **HTTPS**：建议使用 Nginx/Caddy 终止 TLS 并反向代理到 `127.0.0.1:8080`，同时设置 `AGENTLINK_COOKIE_SECURE=1` 与正确的 `AGENTLINK_PUBLIC_URL`。
- **公网入口探测**：生产环境不要设置 `AGENTLINK_ALLOW_PRIVATE_PROBE`，以保持对回环地址、内网段与云元数据地址的 SSRF 拦截。
- **管理员凭证**：系统没有默认管理员或默认密码；上线前通过 `AGENTLINK_ADMIN_*` 显式创建第一位管理员，并离线保存密码；如需换绑管理员邮箱或重置密码，请由其他超级管理员在数据库中人工处理。
- **数据备份**：默认数据位于 `data/agentlink.db`（SQLite，WAL 模式）与 `data/avatars/`；备份前可短暂停服或使用 SQLite 在线备份工具。
- **密码策略**：系统强制管理员与普通用户新密码均满足：10–64 位、至少包含大写/小写/数字/特殊字符中的 3 类、不含 4 位重复字符、不含 5 位连续递增/递减序列、不命中常见弱密码与键盘序列、不等于邮箱且不包含邮箱前缀。
- **管理员自身被误操作**：系统不允许封禁超级管理员、不允许封禁自己、不允许撤销最后一个超级管理员；若唯一超级管理员忘记密码，可在开发环境重置数据库或手动修改 `users.password_hash`（Argon2id 哈希）恢复。

---

## 12. 常见问题

**Q：管理后台入口在哪里？**
A：用管理员账号登录后，控制台左侧栏底部「管理后台」；或直接访问 `/#/admin`。

**Q：普通管理员看不到 OAuth 的保存按钮？**
A：这是按角色限制的：OAuth 敏感配置仅 `superadmin` 可修改，界面为只读展示。请使用超级管理员账号操作或先提升角色。

**Q：修改配置后需要重启服务吗？**
A：不需要。全站配置、页面 CMS、公告、用户类型、OAuth 参数保存后均立即生效（热加载）。修改 `.env`/环境变量（如 `AGENTLINK_MASTER_KEY`、`PORT`）才需要重启。

**Q：封禁用户后如何告知对方管理员邮箱？**
A：封禁弹窗、API 错误包（`admin_email`）、CLI 终端提示与 Web Terminal 提示均会读取「站点配置 → 管理员联系邮箱」。修改该配置后立即生效。

**Q：头像、Logo 等资源如何进入仓库/部署？**
A：站点内置图标为 `web/assets/logo.svg`；管理员/用户上传的头像经魔数校验并转码为 512px 以内 WebP 后保存在 `data/avatars/`，通过 `/uploads/avatars/...` 提供访问，被 `X-Content-Type-Options: nosniff` 与 `X-Frame-Options: DENY` 等安全头保护。

**Q：如何验证管理员功能是否正常？**
A：在独立的测试库上运行仓库自带冒烟测试，并设置 `AL_ADMIN_EMAIL` / `AL_ADMIN_PASSWORD` 指向该测试库的超级管理员：`AL_ADMIN_EMAIL=admin@example.com AL_ADMIN_PASSWORD=... python scripts/smoke_test.py`。测试会覆盖封禁/解封、公告、配置热更新、CMS 保存与公开读取、用户类型、中继与审计日志等检查，并写入测试数据，请勿在已上线生产库上直接运行。
