(function () {
  const AL = (window.AL = window.AL || {});

  const SECTIONS = [
    ['quickstart', '快速开始', '下载并连接第一台设备'],
    ['cli', 'CLI 命令', '设备、网络、中继与更新'],
    ['api', '调用 API', 'HTTP 接口与错误码'],
    ['acl', '访问控制', '只允许可信的调用端'],
    ['mcp', '接入 MCP', '在 AI 客户端中使用远程工具'],
    ['skill', 'Agent Skill', '下载并配置远程助手技能'],
  ];

  function code(text, copy) {
    return `<div class="code-block${copy ? ' copyable' : ''}"${copy ? ` data-copy="${AL.esc(text)}" data-copy-msg="已复制"` : ''}>${AL.esc(text)}</div>`;
  }

  const CONTENT = {
    quickstart: `
      <section class="doc-section">
        <div class="doc-eyebrow">GET STARTED</div>
        <h1>使用文档</h1>
        <p class="doc-lead">AgentLink 把你的设备安全地交给 AI Agent 使用：在本机安装一个轻量客户端，绑定 Device Key，之后就可以从任意位置执行命令、打开终端或接入 MCP 工具。</p>
        <div class="doc-steps">
          <div class="doc-step"><span class="doc-step-no">01</span><h3>创建账号并添加设备</h3><p>登录控制台，在「密钥管理」中创建一个 Key 并复制保存（只显示一次）。</p></div>
          <div class="doc-step"><span class="doc-step-no">02</span><h3>在目标设备安装客户端</h3><p>从<a href="#/download">下载页</a>获取对应系统的 AgentLink，运行安装向导完成绑定。向导会检测网络环境，并可选择开启开机自启。</p></div>
          <div class="doc-step"><span class="doc-step-no">03</span><h3>发起第一次远程调用</h3><p>使用网页终端、本机 CLI 或 MCP 工具执行命令。设备在线后，控制台会显示当前链路与心跳。</p></div>
        </div>
      </section>
      <section class="doc-section">
        <h2>绑定设备</h2>
        <p>运行交互式向导，按提示粘贴 Device Key：</p>
        ${code('agentlink setup', true)}
        <p>非交互环境（例如自动化部署）可一次传入：</p>
        ${code('agentlink setup --server https://你的控制面地址 --key al_live_xxxx --yes --relay false --limit 10mbps', true)}
        <div class="doc-note"><strong>提示：</strong>Device Key 只在创建时显示一次，请妥善保存，不要提交到代码仓库或发给不可信的人。</div>
      </section>
      <section class="doc-section">
        <h2>常用检查</h2>
        ${code('agentlink status        # 绑定、在线状态与链路\nagentlink devices       # 同账号允许操作的机器\nagentlink logs -n 100   # 查看本机日志\nagentlink update --check # 检查新版本 / agentlink update 安装', true)}
        <p>需要帮助？可以查看<a href="#/docs/cli">CLI 命令</a>、<a href="#/docs/mcp">MCP 接入</a>，或在<a href="#/about">关于页面</a>联系管理员。</p>
      </section>`,

    cli: `
      <section class="doc-section">
        <div class="doc-eyebrow">CLI REFERENCE</div>
        <h1>CLI 命令</h1>
        <p class="doc-lead">AgentLink 客户端只有一个可执行文件，支持 Linux、Windows 与 macOS。以下命令在已绑定设备的终端中运行。</p>
      </section>
      <section class="doc-section">
        <h2>设备与守护进程</h2>
        <div class="doc-table-wrap"><table class="doc-table"><thead><tr><th>命令</th><th>说明</th></tr></thead><tbody>
          <tr><td>${code('agentlink setup')}</td><td>初始化或重新配置客户端，绑定 Device Key</td></tr>
          <tr><td>${code('agentlink start / stop / restart')}</td><td>控制后台守护进程（使用 systemd 等进程管理时请通过服务管理）</td></tr>
          <tr><td>${code('agentlink status')}</td><td>查看绑定、在线状态、链路与开机自启状态</td></tr>
          <tr><td>${code('agentlink logs -n 100')}</td><td>查看本地日志，可加 <code>--type shell|acl|relay|system</code> 与 <code>--follow</code></td></tr>
          <tr><td>${code('agentlink panel --open')}</td><td>打开本机管理面板（默认 127.0.0.1:19800）</td></tr>
          <tr><td>${code('agentlink devices [--json]')}</td><td>列出同账号设备、在线状态以及是否允许当前设备操作</td></tr>
          <tr><td>${code('agentlink update [--check] [--auto on|off]')}</td><td>检查并安装新版本；默认开启后台自动更新，可查看或关闭</td></tr>
        </tbody></table></div>
      </section>
      <section class="doc-section">
        <h2>远程执行</h2>
        ${code('agentlink devices\nagentlink exec --target 构建机 --cmd "uptime && df -h" --cwd /tmp --timeout 60\nagentlink exec --cmd "df -h"   # 仅一台在线且允许的机器时自动选择', true)}
        <p>运行 <code>agentlink setup</code> 绑定 Key 后，本机即成为同账号的已签名调用端：<code>agentlink devices</code> 会列出同账号设备，并标记哪些机器允许当前设备操作（目标为允许全部，或目标 ACL 白名单包含本机 Key）。<code>--target</code> 支持设备名称、主机名、备注或 <code>key_id</code>，也兼容完整的 <code>al_live_...</code> Device Key；未授权的目标会被客户端和服务端同时拒绝。</p>
      </section>
      <section class="doc-section">
        <h2>中继与网络</h2>
        <div class="doc-table-wrap"><table class="doc-table"><thead><tr><th>命令</th><th>说明</th></tr></thead><tbody>
          <tr><td>${code('agentlink relay status')}</td><td>查看中继贡献状态、速率与今日流量</td></tr>
          <tr><td>${code('agentlink relay enable / disable')}</td><td>开启或关闭社区中继贡献</td></tr>
          <tr><td>${code('agentlink relay limit 10mbps')}</td><td>设置贡献带宽上限</td></tr>
          <tr><td>${code('agentlink relay name 我的节点')}</td><td>设置节点显示名称</td></tr>
          <tr><td>${code('agentlink net status / test')}</td><td>查看直连网络状态、测试公网可达性</td></tr>
          <tr><td>${code('agentlink net public-endpoint verify')}</td><td>验证自定义公网入口</td></tr>
        </tbody></table></div>
      </section>
      <section class="doc-section">
        <h2>配置文件位置</h2>
        <p>默认位于系统配置目录下的 <code>agentlink/config.toml</code>（Windows 为 <code>%APPDATA%\\agentlink</code>，Linux 为 <code>~/.config/agentlink</code>）。可用环境变量 <code>AGENTLINK_HOME</code> 指定独立目录，用于多实例或服务端部署。</p>
      </section>`,

    api: `
      <section class="doc-section">
        <div class="doc-eyebrow">HTTP API</div>
        <h1>调用 API</h1>
        <p class="doc-lead">控制面为每个设备 Key 提供统一的执行入口。无客户端环境可以直接使用 HTTP；如需通过 ACL 白名单，请使用 CLI 或 MCP。</p>
      </section>
      <section class="doc-section">
        <h2>执行命令</h2>
        ${code('curl -X POST "' + location.origin + '/api/v1/agent/exec" \\\n  -H "Content-Type: application/json" \\\n  -H "X-Agent-Key: al_live_目标设备Key" \\\n  -d \'{"command":"uname -a","timeout_sec":60}\'', true)}
        <p>请求体字段：<code>command</code>（必填，最长 32768 字节）、<code>timeout_sec</code>（默认 60，最大按账号权限）、可选 <code>cwd</code>、<code>env</code>。成功返回：</p>
        ${code('{\n  "exit_code": 0,\n  "stdout": "...",\n  "stderr": "",\n  "duration_ms": 32,\n  "route": "relay",\n  "request_id": "..."\n}')}
      </section>
      <section class="doc-section">
        <h2>其它端点</h2>
        <div class="doc-table-wrap"><table class="doc-table"><thead><tr><th>接口</th><th>说明</th></tr></thead><tbody>
          <tr><td>${code('GET /api/v1/agent/status')}</td><td>查询设备在线状态、主机信息与 ACL 模式（Key 可放查询参数或 X-Agent-Key）</td></tr>
          <tr><td>${code('GET /api/v1/agent/terminals')}</td><td>列出目标设备可用终端</td></tr>
          <tr><td>${code('WSS /api/v1/agent/pty')}</td><td>浏览器远程终端 websocket，需要登录会话或代理签名</td></tr>
        </tbody></table></div>
      </section>
      <section class="doc-section">
        <h2>错误码</h2>
        <div class="doc-table-wrap"><table class="doc-table"><thead><tr><th>状态码 / 错误</th><th>含义与处理</th></tr></thead><tbody>
          <tr><td>401 INVALID_KEY</td><td>目标 Key 无效或已失效</td></tr>
          <tr><td>403 ACCOUNT_BANNED</td><td>账号已被封禁，停止重试并联系响应中的管理员邮箱</td></tr>
          <tr><td>403 ACL_CLIENT_REQUIRED</td><td>设备开启了来源白名单，必须使用已绑定的调用端 CLI/MCP</td></tr>
          <tr><td>403 ACL_KEY_DENIED</td><td>调用端不在白名单，或签名校验失败</td></tr>
          <tr><td>403 ACL_SIGNATURE_EXPIRED / ACL_NONCE_REPLAY</td><td>请求时间戳过期或重复；校准本机时间后重新调用</td></tr>
          <tr><td>429 RATE_LIMITED</td><td>请求过于频繁，降低频率后重试</td></tr>
          <tr><td>503 DEVICE_OFFLINE</td><td>目标设备离线，请检查客户端与网络</td></tr>
        </tbody></table></div>
      </section>`,

    acl: `
      <section class="doc-section">
        <div class="doc-eyebrow">ACCESS CONTROL</div>
        <h1>访问控制</h1>
        <p class="doc-lead">默认情况下，拥有设备 Key 即可调用该设备。开启来源白名单后，只有你在控制台明确允许、且能完成 Ed25519 签名的调用端 Key 才能访问。</p>
      </section>
      <section class="doc-section">
        <h2>开启白名单</h2>
        <div class="doc-steps">
          <div class="doc-step"><span class="doc-step-no">01</span><h3>准备调用端</h3><p>在需要发起调用的机器上运行 <code>agentlink setup</code>，为其创建并绑定独立的调用端 Key。</p></div>
          <div class="doc-step"><span class="doc-step-no">02</span><h3>添加允许列表</h3><p>在控制台「访问控制」中选择目标设备与调用端 Key，保存后设备 ACL 模式变为 <code>allow_list</code>。</p></div>
          <div class="doc-step"><span class="doc-step-no">03</span><h3>通过 CLI / MCP 调用</h3><p>调用端会自动在请求头携带 <code>X-Caller-Key</code>、<code>X-Timestamp</code>、<code>X-Nonce</code> 与 <code>X-Signature</code>。被允许后即可用 <code>agentlink exec --target 设备名</code> 或 MCP 直接操作同账号允许的机器。</p></div>
        </div>
        <div class="doc-note"><strong>注意：</strong>开启白名单后，纯 HTTP 调用（只带目标 Key）会被拒绝并返回 <code>ACL_CLIENT_REQUIRED</code>。如果设备所有者尚未添加你的调用端，请联系对方在控制台添加。</div>
      </section>
      <section class="doc-section">
        <h2>排错建议</h2>
        <ul class="doc-list">
          <li>确认调用端与目标设备不是同一个 Key 误配，且本机配置的调用端身份已绑定到账号。</li>
          <li>本机时间偏差过大会导致 <code>ACL_SIGNATURE_EXPIRED</code>，请开启时间同步。</li>
          <li>更换或重置调用端 Key 后需要重新将其加入白名单。</li>
        </ul>
      </section>`,

    mcp: `
      <section class="doc-section">
        <div class="doc-eyebrow">MODEL CONTEXT PROTOCOL</div>
        <h1>接入 MCP</h1>
        <p class="doc-lead">AgentLink 客户端内置一个本机 MCP（stdio）服务，把远程设备能力作为工具直接提供给 Claude Desktop、Cursor、Cherry Studio 等 AI 客户端，无需再手写提示词模板。</p>
      </section>
      <section class="doc-section">
        <h2>1. 配置客户端</h2>
        <p>在支持 stdio MCP 的客户端配置中加入以下服务器条目（<code>--target</code> 可省略，默认自动选择唯一在线且允许的机器）：</p>
        ${code(JSON.stringify({ mcpServers: { agentlink: { command: 'agentlink', args: ['mcp'] } } }, null, 2), true)}
        <p>Windows 中如果 <code>agentlink</code> 不在 PATH，请将 <code>command</code> 写成可执行文件完整路径。可通过 <code>args</code> 中的 <code>--server https://你的控制面地址</code> 覆盖控制面，或使用 <code>--target 构建机</code> / 环境变量 <code>AGENTLINK_TARGET</code> 固定默认目标（支持同账号设备名称、主机名、备注、key_id 或完整 Key）。</p>
      </section>
      <section class="doc-section">
        <h2>2. 提供的工具</h2>
        <div class="doc-table-wrap"><table class="doc-table"><thead><tr><th>工具</th><th>用途</th></tr></thead><tbody>
          <tr><td><code>agentlink_devices</code></td><td>列出同账号已绑定设备、在线状态、ACL 模式以及是否允许本机操作</td></tr>
          <tr><td><code>agentlink_exec</code></td><td>在目标设备执行非交互式 Shell 命令，返回 exit_code、stdout、stderr、route；可选参数 <code>target</code></td></tr>
          <tr><td><code>agentlink_status</code></td><td>查看目标设备在线状态、主机信息、ACL 模式与最近心跳；可选参数 <code>target</code></td></tr>
          <tr><td><code>agentlink_terminals</code></td><td>列出目标设备可用的交互式终端；可选参数 <code>target</code></td></tr>
        </tbody></table></div>
        <p>MCP 服务复用本机 <code>agentlink setup</code> 生成的调用端身份，自动完成签名，因此同样适用于开启白名单的设备。只需在任务中说“操作构建机”或传入 <code>target</code>，即可直接调用同账号允许的机器。</p>
      </section>
      <section class="doc-section">
        <h2>3. 手动验证</h2>
        ${code('echo \'{"jsonrpc":"2.0","id":1,"method":"tools/list"}\' | agentlink mcp', true)}
        <div class="doc-note"><strong>说明：</strong>stdio 模式下标准输出只承载协议消息，日志会写到标准错误；请确保 MCP 客户端只读取协议输出。</div>
        <p>希望 AI 助手更稳定地遵循执行流程？可以同时下载 <a href="/assets/agentlink-skill.md" download="agentlink-skill.md">agentlink-skill.md</a>，或查看<a href="#/docs/skill">Agent Skill</a>。</p>
      </section>`,

    skill: `
      <section class="doc-section">
        <div class="doc-eyebrow">AGENT SKILL</div>
        <h1>Agent Skill</h1>
        <p class="doc-lead">Skill 是一份给 AI 助手的完整操作说明，涵盖安装绑定、同账号设备发现、CLI / MCP / HTTP 调用、ACL 白名单、自动更新、网络维护、安全约束、错误恢复与典型示例。它适用于支持 Agent Skills（SKILL.md）的助手，也可以作为通用提示词使用。</p>
      </section>
      <section class="doc-section">
        <h2>下载与安装</h2>
        <div class="doc-download-row">
          <a class="btn btn-primary" href="/assets/agentlink-skill.md" download="agentlink-skill.md">${AL.icon('download', 16)} 下载 SKILL.md</a>
          <a class="btn" href="#/console/skill">在控制台查看提示词</a>
        </div>
        <p>将下载的文件保存为 <code>agentlink/SKILL.md</code> 并放入助手的 Skills 目录（例如项目内 <code>.claude/skills/agentlink/SKILL.md</code>）。或者直接把文件内容粘贴到助手的系统提示词中。Skill 不要求写入真实 Device Key：在本机运行 <code>agentlink setup</code> 绑定后，助手即可用设备名称或 <code>key_id</code> 操作同账号允许的机器。</p>
        ${code('# 示例：Claude Code 项目级安装\nmkdir -p .claude/skills/agentlink\ncurl -fsSL ' + location.origin + '/assets/agentlink-skill.md -o .claude/skills/agentlink/SKILL.md', true)}
        <div class="doc-note"><strong>安全提示：</strong>不要把真实 Device Key 写进要分享的 Skill 文件或仓库。需要签名访问 ACL 设备时，请在本机使用 <code>agentlink mcp --target …</code>，密钥保存在本机配置中。</div>
      </section>
      <section class="doc-section">
        <h2>Skill 包含什么</h2>
        <ul class="doc-list">
          <li><strong>快速决策流程：</strong>先检查本机 CLI，再用 <code>agentlink devices</code> 发现设备，按「在线 + 可操作」筛选目标。</li>
          <li><strong>安装与绑定：</strong>Windows 安装器、Linux / macOS 二进制、交互式与非交互式 <code>setup</code>、守护进程与本地面板。</li>
          <li><strong>设备发现：</strong><code>devices [--json]</code> 字段说明、目标优先级（名称 / 主机名 / 备注 / key_id / 完整 Key）与自动选择规则。</li>
          <li><strong>远程执行：</strong><code>exec</code> 的 <code>--target</code>、<code>--cmd</code>、<code>--cwd</code>、<code>--timeout</code>，退出码与日志。</li>
          <li><strong>状态与终端：</strong><code>status --target</code>、MCP <code>agentlink_status</code> / <code>agentlink_terminals</code>。</li>
          <li><strong>MCP 接入：</strong>stdio 配置示例、四个工具及参数、环境变量、手动 JSON-RPC 验证、stdout / stderr 约定。</li>
          <li><strong>HTTP API：</strong>curl 示例、请求体与响应字段、仅适用于未开白名单的目标。</li>
          <li><strong>ACL 与同账号：</strong>allow_all / allow_list 区别、签名头、白名单被拒的处理方式。</li>
          <li><strong>更新与网络：</strong><code>update --check</code>、自动更新开关、中继与网络状态命令。</li>
          <li><strong>安全与错误恢复：</strong>高风险操作确认、退出码判断、离线 / ACL / 限流 / 封禁 / 更新失败的处理表。</li>
          <li><strong>典型示例：</strong>查看磁盘内存、多设备选择、ACL 被拒、Windows 终端、检查更新。</li>
        </ul>
      </section>`,
  };

  AL.renderDocs = async function (root, section) {
    const key = CONTENT[section] ? section : 'quickstart';
    let site = AL.state.site || {};
    root.innerHTML = `${AL.header('docs')}
      <main class="docs-page"><div class="container docs-layout">
        <aside class="docs-nav" aria-label="使用文档目录">
          <div class="docs-nav-title">使用文档</div>
          ${SECTIONS.map(([id, label, hint]) => `<a href="#/docs/${id}" class="${id === key ? 'active' : ''}" data-doc="${id}"><strong>${label}</strong><span>${hint}</span></a>`).join('')}
          <div class="docs-nav-divider"></div>
          <a href="/assets/agentlink-skill.md" download="agentlink-skill.md"><strong>下载 Agent Skill</strong><span>SKILL.md · 可放入助手技能目录</span></a>
        </aside>
        <article class="docs-article">${CONTENT[key]}
          <div class="docs-pager">
            ${SECTIONS.map(([id, label], i) => i > 0 && SECTIONS[i - 1][0] === key ? `<a class="docs-prev" href="#/docs/${id}">← ${label}</a>` : '').join('')}
            ${SECTIONS.map(([id, label], i) => i < SECTIONS.length - 1 && SECTIONS[i + 1][0] === key ? `<a class="docs-next" href="#/docs/${id}">${label} →</a>` : '').join('')}
          </div>
        </article>
      </div></main>
      ${AL.footer()}`;
    AL.bindCommon(root);
    root.querySelectorAll('.docs-article code').forEach((c) => {
      if (c.closest('.code-block') || c.closest('pre')) return;
      c.classList.add('doc-inline-code');
    });
  };
})();
