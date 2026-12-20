(function () {
  const AL = (window.AL = window.AL || {});
  AL._cleanups = [];
  AL.registerCleanup = function (fn) {
    AL._cleanups.push(fn);
  };
  AL.runCleanups = function () {
    (AL._cleanups || []).forEach((fn) => {
      try { fn(); } catch (_) {}
    });
    AL._cleanups = [];
    AL.clearTimers();
  };

  const NAV = [
    ['overview', '总览', 'home'],
    ['keys', '设备与 Key', 'key'],
    ['terminal', 'Web Terminal', 'terminal'],
    ['acl', '访问控制 ACL', 'shield'],
    ['relay', '中继贡献', 'globe'],
    ['logs', '本地日志', 'file'],
    ['skill', 'Agent Skill', 'sparkles'],
    ['announcements', '公告', 'bell'],
    ['security', '账号与安全', 'lock'],
  ];
  const TITLES = {
    overview: ['控制台总览', '设备在线状态、链路与中继贡献一眼掌握'],
    keys: ['设备与 Key', '每个 Key 严格 1:1 绑定一台设备；生成后可查看设备画像与实时负载'],
    terminal: ['Web 终端', '通过加密连接远程操作你的设备'],
    acl: ['访问控制', '选择允许调用这台设备的其他设备'],
    relay: ['中继贡献', '查看你的中继节点、实时拥挤度与贡献值明细'],
    logs: ['本地日志', 'Shell / ACL / 中继 / 系统日志默认只存本地设备，按需经 E2EE 通道实时拉取'],
    skill: ['Agent Skill 与提示词模板', '一键复制给异地 AI Agent，让它通过官方接口或 CLI 调用远程 Shell'],
    announcements: ['公告中心', '平台公告、版本更新、维护通知与安全提醒'],
    security: ['账号与安全', '个人资料、多邮箱绑定、第三方账号、密码与会话管理'],
  };

  function sidebar(active) {
    const me = AL.state.me || {};
    const isAdmin = me.role === 'admin' || me.role === 'superadmin';
    return `<aside class="sidebar" id="console-sidebar">
      <div class="sidebar-brand"><a class="brand" href="#/">${AL.brandMark()}<span>${AL.esc((AL.state.site && AL.state.site.site_name) || 'AgentLink')}</span></a><button class="btn btn-icon btn-ghost sidebar-close" type="button" aria-label="收起导航">${AL.icon('x', 18)}</button></div>
      <div class="sidebar-nav">
        <div class="sidebar-label">工作台</div>
        ${NAV.map(([id, label, icon]) => `<a class="side-link ${active === id ? 'active' : ''}" href="#/console/${id}">${AL.icon(icon, 17)}<span>${label}</span>${id === 'announcements' && AL.state.unread ? `<span class="sl-badge">${AL.state.unread}</span>` : ''}</a>`).join('')}
        <div class="sidebar-label">其他</div>
        <a class="side-link" href="#/download">${AL.icon('download', 17)}<span>下载 CLI</span></a>
        ${isAdmin ? `<a class="side-link" href="#/admin">${AL.icon('settings', 17)}<span>管理后台</span></a>` : ''}
        <a class="side-link" href="#/relay">${AL.icon('globe', 17)}<span>公开中继网络</span></a>
      </div>
      <div class="sidebar-foot">AgentLink v${AL.esc((AL.state.site && AL.state.site.app_version) || '1.0.0')} · 全部功能免费</div>
    </aside>`;
  }

  AL.consoleShell = function (root, active, extraTitle, extraSub) {
    const me = AL.state.me || {};
    const t = TITLES[active] || ['控制台', ''];
    const title = extraTitle || t[0];
    const sub = extraSub || t[1];
    root.innerHTML = `<div class="console-shell">
      ${sidebar(active)}
      <button class="sidebar-overlay" type="button" aria-label="收起导航" hidden></button>
      <div class="console-main">
        <div class="console-topbar">
          <button class="btn btn-icon btn-ghost mobile-menu-btn" id="console-menu-btn" style="display:none">${AL.icon('menu', 18)}</button>
          <div class="page-title">${AL.esc(title)}</div>
          <div style="margin-left:auto;display:flex;align-items:center;gap:8px">
            <button class="cmd-btn" id="cmd-k-btn">${AL.icon('search', 14)}<span class="hide-sm">搜索设备 / 页面</span><kbd>Ctrl K</kbd></button>
            <a class="btn btn-icon btn-ghost" href="#/console/announcements" title="公告" style="position:relative">${AL.icon('bell', 17)}${AL.state.unread ? `<span style="position:absolute;top:1px;right:1px;width:7px;height:7px;border-radius:50%;background:var(--red)"></span>` : ''}</a>
            ${AL.theme.buttonHtml()}
            <a class="user-chip" href="#/console/security">
              <span class="avatar">${me.avatar_url ? `<img src="${AL.esc(me.avatar_url)}" alt="">` : AL.esc((me.nickname || 'U').slice(0, 1))}</span>
              <span class="hide-sm">${AL.esc(me.nickname || '')}</span>
            </a>
          </div>
        </div>
        <div class="console-content" id="console-content">
          <div class="page-head"><div><h2>${AL.esc(title)}</h2><p>${AL.esc(sub)}</p></div></div>
          <div id="console-body"></div>
        </div>
      </div>
    </div>`;
    AL.bindMobileSidebar(root);
    AL.enhanceSelects(root);
    root.querySelectorAll('[data-theme-toggle]').forEach((b) => b.addEventListener('click', () => AL.theme.toggle()));
    root.querySelector('#cmd-k-btn').addEventListener('click', () => openCommandPalette(root));
    document.onkeydown = (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        openCommandPalette(root);
      }
    };
    return root.querySelector('#console-body');
  };

  async function openCommandPalette(root) {
    const keys = (AL.consoleKeys || []).length ? AL.consoleKeys : await AL.fetchKeys(true).catch(() => []);
    const overlay = AL.modal(
      `<div class="field"><input class="input" id="cmdk-input" placeholder="搜索设备名称 / Key 备注 / 页面…" autofocus></div><div id="cmdk-list" style="max-height:360px;overflow-y:auto;display:flex;flex-direction:column;gap:4px"></div>`,
      { sticky: true }
    );
    const input = overlay.querySelector('#cmdk-input');
    const list = overlay.querySelector('#cmdk-list');
    const items = NAV.map(([id, label]) => ({ label: '页面 · ' + label, sub: '', href: '#/console/' + id })).concat(
      keys.map((k) => ({
        label: '设备 · ' + (k.remark || (k.device && k.device.hostname) || k.key_display),
        sub: `${k.key_display} · ${AL.statusInfo(k.status).label}`,
        href: k.status === 'online' ? '#/console/terminal?key=' + k.id : '#/console/keys',
      }))
    );
    const render = (q) => {
      const filtered = items.filter((it) => !q || (it.label + it.sub).toLowerCase().includes(q.toLowerCase()));
      list.innerHTML = filtered.length
        ? filtered.slice(0, 30).map((it) => `<a href="${it.href}" data-cmdk-close style="display:flex;justify-content:space-between;gap:12px;padding:9px 10px;border-radius:0;background:var(--panel-2);font-size:13px"><span>${AL.esc(it.label)}</span><span class="muted" style="font-size:11.5px">${AL.esc(it.sub)}</span></a>`).join('')
        : '<div class="muted" style="padding:16px;text-align:center">没有匹配结果</div>';
      list.querySelectorAll('a').forEach((a) => a.addEventListener('click', () => overlay.remove()));
    };
    render('');
    input.focus();
    input.addEventListener('input', () => render(input.value));
    overlay.addEventListener('keydown', (e) => { if (e.key === 'Escape') overlay.remove(); });
  }

  AL.fetchKeys = async function (force) {
    if (!force && AL.consoleKeys && Date.now() - (AL._keysAt || 0) < 8000) return AL.consoleKeys;
    const data = await AL.api('/api/v1/keys');
    AL.consoleKeys = data.keys || [];
    AL._keysAt = Date.now();
    return AL.consoleKeys;
  };

  function badgeStatus(s) {
    const i = AL.statusInfo(s);
    return `<span class="badge ${i.cls}"><span class="dot"></span>${i.label}</span>`;
  }
  function badgeRoute(r) {
    if (!r || r === 'none') return '';
    const i = AL.routeInfo(r);
    return `<span class="badge ${i.cls}">${AL.icon(i.icon, 11)} ${i.label}</span>`;
  }
  function keyName(k) {
    return k.remark || (k.device && k.device.hostname) || '未命名设备';
  }
  function metricBar(label, percent, detail) {
    const p = Math.max(0, Math.min(100, Number(percent || 0)));
    const cls = p >= 85 ? 'hot' : p >= 60 ? 'warn' : 'ok';
    return `<div class="metric-row"><span class="mr-label">${label}</span><div class="meter ${cls} grow"><i style="width:${p}%"></i></div><span class="mr-val">${detail != null ? detail : p.toFixed(0) + '%'}</span></div>`;
  }

  // ---------------------------------------------------------------------------
  // Overview
  // ---------------------------------------------------------------------------
  AL.renderConsoleOverview = async function (root) {
    const body = AL.consoleShell(root, 'overview');
    let keys = [], relay = { nodes: [] }, anns = { announcements: [] };
    try {
      [keys, relay, anns] = await Promise.all([AL.fetchKeys(true), AL.api('/api/v1/relay/my').catch(() => ({ nodes: [] })), AL.api('/api/v1/announcements')]);
    } catch (e) {
      body.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`;
      return;
    }
    const online = keys.filter((k) => k.status === 'online').length;
    const relayNodes = relay.nodes || [];
    const monthScore = relayNodes.reduce((s, n) => s + Number(n.month_contribution || 0), 0);
    const monthBytes = relayNodes.reduce((s, n) => s + Number(n.month_valid_bytes || 0), 0);
    const list = anns.announcements || [];
    const bound = keys.filter((k) => k.bound).length;
    const onlineRelays = relayNodes.filter((n) => n.status === 'online').length;
    const onlineDevices = keys.filter((k) => k.device && k.device.is_online);
    const average = (metric) => onlineDevices.length ? onlineDevices.reduce((sum, k) => sum + Number((k.device.metrics || {})[metric] || 0), 0) / onlineDevices.length : 0;
    body.innerHTML = `
      <div class="stat-grid">
        <div class="stat-card"><div class="sc-label">${AL.icon('key', 14)} 设备 Key</div><div class="sc-value">${keys.length}</div><div class="sc-sub">已接入 ${keys.filter((k) => k.bound).length} 台 · 在线 ${online} 台</div></div>
        <div class="stat-card"><div class="sc-label">${AL.icon('activity', 14)} 在线设备</div><div class="sc-value" style="color:${online ? 'var(--emerald)' : 'var(--muted)'}">${online}</div><div class="sc-sub">不限设备数量 · 全部功能免费</div></div>
        <div class="stat-card"><div class="sc-label">${AL.icon('globe', 14)} 我的中继节点</div><div class="sc-value">${relayNodes.filter((n) => n.status === 'online').length}<span class="muted" style="font-size:14px;font-weight:400"> / ${relayNodes.length}</span></div><div class="sc-sub">${relay.allow_relay ? '可贡献社区中继' : '当前用户类型未开放中继'}</div></div>
        <div class="stat-card"><div class="sc-label">${AL.icon('zap', 14)} 本月贡献值</div><div class="sc-value" style="color:var(--cyan)">${AL.fmtScore(monthScore)}</div><div class="sc-sub">有效转发 ${AL.fmtBytes(monthBytes)}</div></div>
      </div>
      <div class="dashboard-grid mb-16">
        <div class="card">
          <div class="section-title">设备仪表盘</div>
          <div class="dashboard-ring-row">${AL.donut([
            { label: '在线', value: online, color: 'var(--success)' },
            { label: '离线', value: Math.max(0, bound - online), color: 'var(--border-strong)' },
          ], { label: '在线设备', value: online })}${AL.chartLegend([{ label: '已绑定设备', value: bound, color: 'var(--primary)' }, { label: '未绑定 Key', value: keys.length - bound, color: 'var(--border-strong)' }])}</div>
        </div>
        <div class="card dashboard-span-2">
          <div class="row between mb-12"><div class="section-title" style="margin:0">设备资源概览</div><span class="muted" style="font-size:12px">在线设备平均值</span></div>
          <div class="resource-gauges">
            <div class="resource-gauge"><div class="resource-gauge-head"><span>${AL.icon('cpu', 15)} CPU</span><b>${average('cpu_percent').toFixed(1)}%</b></div><div class="meter ${average('cpu_percent') >= 85 ? 'hot' : average('cpu_percent') >= 60 ? 'warn' : 'ok'}"><i style="width:${Math.min(100, average('cpu_percent'))}%"></i></div></div>
            <div class="resource-gauge"><div class="resource-gauge-head"><span>${AL.icon('layers', 15)} 内存</span><b>${average('mem_percent').toFixed(1)}%</b></div><div class="meter ${average('mem_percent') >= 85 ? 'hot' : average('mem_percent') >= 60 ? 'warn' : 'ok'}"><i style="width:${Math.min(100, average('mem_percent'))}%"></i></div></div>
          </div>
          <div class="dashboard-footnote">基于 ${onlineDevices.length} 台在线设备最近一次上报的遥测数据</div>
        </div>
        <div class="card">
          <div class="section-title">中继仪表盘</div>
          <div class="dashboard-ring-row">${AL.donut([
            { label: '在线', value: onlineRelays, color: 'var(--primary)' },
            { label: '其他', value: relayNodes.length - onlineRelays, color: 'var(--border-strong)' },
          ], { label: '中继节点', value: relayNodes.length })}${AL.chartLegend([{ label: '在线节点', value: onlineRelays, color: 'var(--success)' }, { label: '本月有效转发', value: AL.fmtBytes(monthBytes), color: 'var(--primary)' }])}</div>
        </div>
      </div>
      <div style="display:grid;grid-template-columns:1.45fr .75fr;gap:18px" class="ov-grid">
        <div>
          <div class="card mb-16">
            <div class="row between mb-12"><div class="section-title" style="margin:0">我的设备</div><a class="btn btn-sm" href="#/console/keys">管理全部 ${AL.icon('chevron', 13)}</a></div>
            ${keys.length ? `<div class="device-grid" style="grid-template-columns:repeat(auto-fill,minmax(250px,1fr))">
              ${keys.slice(0, 4).map((k) => {
                const d = k.device || {};
                const m = d.metrics || {};
                return `<div class="device-card">
                  <div class="dc-head"><div class="grow"><div class="dc-name">${AL.esc(keyName(k))}</div><div class="dc-key">${AL.esc(k.key_display)}</div></div>${badgeStatus(k.status)}</div>
                  <div class="row gap-8 mb-12" style="flex-wrap:wrap">${badgeRoute(d.current_route)}${k.acl_mode === 'allow_list' ? '<span class="badge badge-indigo">ACL 白名单</span>' : ''}</div>
                  ${d.is_online ? `<div class="mb-8">${metricBar('CPU', m.cpu_percent, (Number(m.cpu_percent || 0)).toFixed(0) + '%')}</div>${metricBar('内存', m.mem_percent, (Number(m.mem_percent || 0)).toFixed(0) + '%')}` : `<div class="muted" style="font-size:12px">最后在线：${d.last_seen_at ? AL.timeAgo(d.last_seen_at) : '尚未接入'}</div>`}
                  <div class="row gap-8 mt-12">
                    <a class="btn btn-sm ${d.is_online ? 'btn-primary' : ''}" href="#/console/terminal?key=${k.id}" ${d.is_online ? '' : 'style="pointer-events:none;opacity:.45"'}>${AL.icon('terminal', 13)} Terminal</a>
                    <button class="btn btn-sm" data-ov-detail="${k.id}">详情</button>
                  </div>
                </div>`;
              }).join('')}</div>` : `<div class="empty-state"><h3>还没有接入任何设备</h3><p>生成一个 Device Key，然后在你的电脑上运行 agentlink setup 完成绑定。</p><button class="btn btn-primary" id="ov-create-key">${AL.icon('plus', 15)} 生成第一个 Key</button></div>`}
          </div>
          <div class="card">
            <div class="section-title">快捷入口</div>
            <div class="row wrap gap-8">
              <button class="btn btn-sm" id="ov-create-key2">${AL.icon('plus', 14)} 生成 Key</button>
              <a class="btn btn-sm" href="#/console/acl">${AL.icon('shield', 14)} 配置 ACL 白名单</a>
              <a class="btn btn-sm" href="#/console/skill">${AL.icon('sparkles', 14)} 复制 Agent Skill</a>
              <a class="btn btn-sm" href="#/console/logs">${AL.icon('file', 14)} 拉取本地日志</a>
              <a class="btn btn-sm" href="#/download">${AL.icon('download', 14)} 下载 Rust CLI</a>
            </div>
          </div>
        </div>
        <div>
          <div class="card mb-16">
            <div class="row between mb-12"><div class="section-title" style="margin:0">最新公告</div><a class="muted" style="font-size:12px" href="#/console/announcements">全部</a></div>
            ${list.length ? list.slice(0, 4).map((a) => `<a href="#/console/announcements" style="display:block;padding:10px 0;border-bottom:1px solid var(--border)">
              <div class="row gap-8 mb-4">${levelBadge(a.level)}${a.is_read ? '' : '<span class="badge badge-cyan" style="padding:0 5px;font-size:10px">未读</span>'}</div>
              <div style="font-size:13px;font-weight:500">${AL.esc(a.title)}</div>
              <div class="muted" style="font-size:11.5px;margin-top:2px">${AL.timeAgo(a.publish_at || a.created_at)}</div>
            </a>`).join('') : '<p class="muted" style="font-size:12.5px;margin:0">暂无公告</p>'}
          </div>
          <div class="card cta-band">
            <div class="row gap-8 mb-8" style="color:var(--cyan)">${AL.icon('router', 18)}<b>贡献社区中继</b></div>
            <p class="muted" style="font-size:12.5px;margin:0 0 12px">公网节点可自愿贡献闲置带宽，参与贡献值排行榜。节点仅转发 E2EE 密文，零知识、可限速、可随时关闭。</p>
            <div class="code-block" style="font-size:11.5px">agentlink relay enable<br>agentlink relay limit 10mbps</div>
            <a class="btn btn-sm btn-block mt-12" href="#/console/relay">查看中继贡献面板</a>
          </div>
        </div>
      </div>`;
    const grid = body.querySelector('.ov-grid');
    if (grid && window.innerWidth <= 1024) grid.style.gridTemplateColumns = '1fr';
    const openCreate = () => openCreateKeyModal();
    const b1 = body.querySelector('#ov-create-key'); if (b1) b1.addEventListener('click', openCreate);
    const b2 = body.querySelector('#ov-create-key2'); if (b2) b2.addEventListener('click', openCreate);
    body.querySelectorAll('[data-ov-detail]').forEach((b) => b.addEventListener('click', () => openDeviceDetail(b.dataset.ovDetail)));
  };

  function levelBadge(level) {
    if (level === 'urgent') return '<span class="badge badge-red">紧急</span>';
    if (level === 'important') return '<span class="badge badge-amber">重要</span>';
    return '<span class="badge badge-gray">普通</span>';
  }

  // ---------------------------------------------------------------------------
  // Keys
  // ---------------------------------------------------------------------------
  AL.renderConsoleKeys = async function (root) {
    const body = AL.consoleShell(root, 'keys');
    let keys;
    try {
      keys = await AL.fetchKeys(true);
    } catch (e) {
      body.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`;
      return;
    }
    body.innerHTML = `
      <div class="row between mb-16 wrap gap-12">
        <div class="row gap-8"><span class="badge badge-cyan">${keys.length} 个 Key</span><span class="badge badge-green">在线 ${keys.filter((k) => k.status === 'online').length}</span><span class="muted" style="font-size:12.5px">每个 Key 严格绑定 1 台电脑 · 不限设备数量</span></div>
        <button class="btn btn-primary" id="keys-create-btn">${AL.icon('plus', 15)} 生成 Key</button>
      </div>
      ${keys.length ? `<div class="device-grid">${keys.map(keyCardHtml).join('')}</div>` : `<div class="empty-state"><h3>还没有 Device Key</h3><p>生成一个 Key 并妥善保存（仅完整展示一次），然后在目标电脑运行 agentlink setup 完成绑定。</p><button class="btn btn-primary" id="keys-empty-create">${AL.icon('plus', 15)} 生成 Key</button></div>`}`;
    const openCreate = () => openCreateKeyModal();
    body.querySelector('#keys-create-btn')?.addEventListener('click', openCreate);
    body.querySelector('#keys-empty-create')?.addEventListener('click', openCreate);
    body.querySelectorAll('[data-key-action]').forEach((b) => {
      b.addEventListener('click', async () => {
        const id = b.dataset.keyId;
        const action = b.dataset.keyAction;
        const k = keys.find((x) => x.id === id);
        if (action === 'remark') return openRemarkModal(k);
        if (action === 'reset') return confirmResetKey(k);
        if (action === 'unbind') return confirmAction('解绑设备', `解绑后原设备将立即下线，Key 保留并可重新绑定新设备。确认解绑「${AL.esc(keyName(k))}」？`, '确认解绑', async () => {
          await AL.api(`/api/v1/keys/${id}/unbind`, { method: 'POST' });
          AL.toast('设备已解绑'); await refreshAndRerender(root, 'keys');
        });
        if (action === 'delete') return confirmAction('删除 Key', `删除后该 Key 立即失效且无法恢复，绑定设备将被强制踢下线。确认删除「${AL.esc(keyName(k))}」？`, '确认删除', async () => {
          await AL.api(`/api/v1/keys/${id}`, { method: 'DELETE' });
          AL.toast('Key 已删除'); await refreshAndRerender(root, 'keys');
        });
        if (action === 'detail') return openDeviceDetail(id);
      });
    });
  };

  function keyCardHtml(k) {
    const d = k.device || {};
    const m = d.metrics || {};
    const r = k.relay_node;
    return `<div class="device-card" data-key-card="${k.id}">
      <div class="dc-head">
        <div class="grow">
          <div class="dc-name">${AL.esc(keyName(k))} <button class="btn btn-icon btn-ghost btn-sm" data-key-action="remark" data-key-id="${k.id}" title="修改备注" style="padding:2px">${AL.icon('edit', 13)}</button></div>
          <div class="dc-key device-cell">${AL.osIcon(d, 17)}${AL.esc(k.key_display)}</div>
        </div>
        ${badgeStatus(k.status)}
      </div>
      <div class="row gap-6 mb-12" style="flex-wrap:wrap">
        ${badgeRoute(d.current_route)}
        ${k.acl_mode === 'allow_list' ? '<span class="badge badge-indigo">ACL 白名单</span>' : '<span class="badge badge-gray">ACL 允许全部</span>'}
        ${r ? `<span class="badge ${r.status === 'online' ? 'badge-green' : 'badge-gray'}">中继 · ${AL.esc(r.node_name || '')}</span>` : ''}
        ${d.public_endpoint_verified ? '<span class="badge badge-sky">公网入口已验证</span>' : ''}
      </div>
      ${d.hostname ? `<dl class="kv" style="grid-template-columns:78px 1fr;font-size:12px;margin:0 0 12px">
        <dt>主机</dt><dd>${AL.esc(d.hostname)} · ${AL.esc(d.device_type || '-')}</dd>
        <dt>系统</dt><dd>${AL.esc(d.os_info || '-')}</dd>
        <dt>网络</dt><dd>${AL.esc((d.lan_ips && d.lan_ips[0]) || '-')} · NAT ${AL.esc(d.nat_type || '-')}</dd>
        <dt>最近心跳</dt><dd>${d.last_seen_at ? AL.timeAgo(d.last_seen_at) : '-'}</dd>
      </dl>` : `<div class="muted" style="font-size:12.5px;margin-bottom:12px">尚未接入设备，请运行 <span class="mono">agentlink setup</span> 完成绑定。</div>`}
      ${d.is_online ? `<div class="mb-8">${metricBar('CPU', m.cpu_percent)}</div>${metricBar('内存', m.mem_percent)}<div class="muted" style="font-size:11.5px;margin-top:4px">负载采集于 ${m.collected_at ? AL.timeAgo(m.collected_at) : '-'}</div>` : ''}
      <div class="row gap-6 mt-12" style="flex-wrap:wrap">
        <a class="btn btn-sm ${d.is_online ? 'btn-primary' : ''}" href="#/console/terminal?key=${k.id}" ${d.is_online ? '' : 'style="pointer-events:none;opacity:.45"'}>${AL.icon('terminal', 13)} Terminal</a>
        <button class="btn btn-sm" data-key-action="detail" data-key-id="${k.id}">${AL.icon('activity', 13)} 监控</button>
        <a class="btn btn-sm" href="#/console/logs?key=${k.id}">${AL.icon('file', 13)} 日志</a>
        <a class="btn btn-sm" href="#/console/acl?key=${k.id}">${AL.icon('shield', 13)} ACL</a>
        <button class="btn btn-sm" data-key-action="reset" data-key-id="${k.id}">${AL.icon('refresh', 13)} 重置</button>
        ${k.bound ? `<button class="btn btn-sm" data-key-action="unbind" data-key-id="${k.id}">解绑</button>` : ''}
        <button class="btn btn-sm btn-danger" data-key-action="delete" data-key-id="${k.id}">${AL.icon('trash', 13)}</button>
      </div>
    </div>`;
  }

  async function refreshAndRerender(root, section) {
    AL.consoleKeys = null;
    AL._keysAt = 0;
    if (section === 'keys') return AL.renderConsoleKeys(root);
    if (section === 'acl') return AL.renderConsoleAcl(root);
  }

  function showPlainKeyModal(data, title) {
    const ov = AL.modal(
      `<div class="modal-head"><h3>${AL.esc(title)}</h3><button class="modal-close" data-close>×</button></div>
      <div class="alert alert-warn">${AL.icon('alert', 15)} ${AL.esc(data.notice || 'Key 仅完整展示一次，请妥善保存。平台仅保存其哈希值，丢失后只能重置。')}</div>
      <div class="code-block" id="new-key-box" title="点击复制 Key" style="font-size:12.5px;word-break:break-all;user-select:all;cursor:pointer">${AL.esc(data.key)}</div>
      <div class="row gap-8 mt-16">
        <button class="btn btn-primary grow" id="copy-new-key">${AL.icon('copy', 15)} 复制 Key</button>
        <button class="btn" data-close>我已妥善保存</button>
      </div>
      <p class="muted mt-12" style="font-size:12px;margin-bottom:0">下一步：在目标电脑运行 <span class="mono">agentlink setup</span>，粘贴该 Key 完成 1:1 绑定。Key 仅完整展示这一次，请立即复制保存。</p>`,
      { sticky: true, cls: 'new-key-modal' }
    );
    const copyKey = () => AL.copy(data.key, 'Key 已复制');
    ov.querySelector('#copy-new-key').addEventListener('click', copyKey);
    ov.querySelector('#new-key-box').addEventListener('click', copyKey);
  }

  function openCreateKeyModal() {
    const ov = AL.modal(
      `<div class="modal-head"><h3>生成 Device Key</h3><button class="modal-close" data-close>×</button></div>
      <div class="field"><label>用途备注（选填）</label><input class="input" id="new-key-remark" placeholder="例如：办公室 Windows 台式机 - 代码构建" maxlength="80"></div>
      <div class="alert alert-info" style="font-size:12.5px">每个 Key 严格 1:1 绑定一台设备，生成后仅完整展示一次。全部功能免费，不限设备数量。</div>
      <div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-primary grow" id="new-key-submit">${AL.icon('key', 15)} 生成 Key</button></div>`
    );
    const submit = async () => {
      const btn = ov.querySelector('#new-key-submit');
      btn.disabled = true; btn.textContent = '生成中…';
      try {
        const remark = ov.querySelector('#new-key-remark').value.trim();
        const data = await AL.api('/api/v1/keys', { method: 'POST', body: { remark } });
        ov.remove();
        AL.consoleKeys = null; AL._keysAt = 0;
        const hash = location.hash;
        if (hash.startsWith('#/console')) AL.rerender();
        // rerender() → route() → AL.closeModal() 会清空所有弹窗，必须在其之后展示 Key
        showPlainKeyModal(data, 'Key 生成成功');
      } catch (e) {
        AL.toast(e.message, 'err');
        btn.disabled = false; btn.textContent = '生成 Key';
      }
    };
    ov.querySelector('#new-key-submit').addEventListener('click', submit);
    ov.querySelector('#new-key-remark').addEventListener('keydown', (e) => { if (e.key === 'Enter') submit(); });
    ov.querySelector('#new-key-remark').focus();
  }

  function openRemarkModal(k) {
    const ov = AL.modal(
      `<div class="modal-head"><h3>修改用途备注</h3><button class="modal-close" data-close>×</button></div>
      <div class="field"><label>备注（最多 80 字）</label><input class="input" id="remark-input" value="${AL.esc(k.remark || '')}" maxlength="80"></div>
      <div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-primary grow" id="remark-save">保存</button></div>`
    );
    const input = ov.querySelector('#remark-input');
    input.focus(); input.select();
    const save = async () => {
      try {
        await AL.api(`/api/v1/keys/${k.id}`, { method: 'PATCH', body: { remark: input.value.trim() } });
        AL.toast('备注已更新'); ov.remove(); AL.consoleKeys = null; AL.rerender();
      } catch (e) { AL.toast(e.message, 'err'); }
    };
    ov.querySelector('#remark-save').addEventListener('click', save);
    input.addEventListener('keydown', (e) => { if (e.key === 'Enter') save(); });
  }

  function confirmResetKey(k) {
    const ov = AL.modal(
      `<div class="modal-head"><h3>重置 Key</h3><button class="modal-close" data-close>×</button></div>
      <div class="alert alert-warn">重置后旧 Key 立即失效，已绑定设备会被强制下线并解除绑定；使用旧 Key 的 Agent 调用将全部失败。确认重置「${AL.esc(keyName(k))}」？</div>
      <div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-danger grow" id="reset-key-confirm">确认重置</button></div>`
    );
    ov.querySelector('#reset-key-confirm').addEventListener('click', async () => {
      try {
        const data = await AL.api(`/api/v1/keys/${k.id}/reset`, { method: 'POST' });
        ov.remove();
        AL.consoleKeys = null; AL._keysAt = 0; AL.rerender();
        // 同上：rerender 会清空弹窗，Key 展示弹窗必须最后弹出
        showPlainKeyModal(data, 'Key 已重置');
      } catch (e) { AL.toast(e.message, 'err'); }
    });
  }

  function confirmAction(title, html, okLabel, fn) {
    const ov = AL.modal(
      `<div class="modal-head"><h3>${AL.esc(title)}</h3><button class="modal-close" data-close>×</button></div>
      <div class="alert alert-warn">${html}</div>
      <div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-danger grow" id="confirm-ok">${AL.esc(okLabel)}</button></div>`
    );
    ov.querySelector('#confirm-ok').addEventListener('click', async () => {
      const b = ov.querySelector('#confirm-ok');
      b.disabled = true; b.textContent = '处理中…';
      try { await fn(); ov.remove(); } catch (e) { AL.toast(e.message, 'err'); b.disabled = false; b.textContent = okLabel; }
    });
  }

  async function openDeviceDetail(keyId) {
    const keys = await AL.fetchKeys(true).catch(() => []);
    const k = keys.find((x) => x.id === keyId);
    if (!k) return;
    const ov = AL.modal(
      `<div class="modal-head"><h3>${AL.icon('activity', 18)} 设备监控 · ${AL.esc(keyName(k))}</h3><button class="modal-close" data-close>×</button></div>
      <div id="detail-body"><div class="muted">正在加载实时遥测…</div></div>`,
      { wide: true, cls: 'detail-drawer' }
    );
    const body = ov.querySelector('#detail-body');
    let tele = null;
    const load = async () => {
      if (!document.body.contains(ov)) return;
      try {
        tele = await AL.api(`/api/v1/keys/${keyId}/telemetry`);
      } catch (e) {
        body.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`;
        return;
      }
      if (!document.body.contains(ov)) return;
      if (!tele.online || !tele.metrics) {
        body.innerHTML = `<div class="alert alert-warn">设备当前离线${tele.last_seen_at ? '，最后在线：' + AL.timeAgo(tele.last_seen_at) : ''}。在线后将每 2 秒自动刷新硬件负载。</div>${hwSpecHtml(tele.hw_spec)}`;
        return;
      }
      const m = tele.metrics;
      const hw = tele.hw_spec || {};
      body.innerHTML = `
        <div class="row gap-8 mb-16 wrap"><span class="badge badge-green"><span class="dot"></span>在线</span>${badgeRoute(tele.current_route)}<span class="muted" style="font-size:12px">最后更新 ${AL.timeAgo(tele.metrics_at)} · 每 2 秒自动刷新</span></div>
        <div class="form-grid-3 mb-16">
          <div class="card tight"><div class="muted" style="font-size:11.5px">CPU 使用率</div><div class="mono" style="font-size:26px;font-weight:600;margin:4px 0 8px">${Number(m.cpu_percent || 0).toFixed(1)}%</div><div class="meter ${m.cpu_percent >= 85 ? 'hot' : m.cpu_percent >= 60 ? 'warn' : 'ok'}"><i style="width:${Math.min(100, m.cpu_percent || 0)}%"></i></div><div class="muted" style="font-size:11px;margin-top:6px">${AL.esc(hw.cpu_model || '')} · ${hw.cpu_cores || '-'} 核</div></div>
          <div class="card tight"><div class="muted" style="font-size:11.5px">内存占用</div><div class="mono" style="font-size:26px;font-weight:600;margin:4px 0 8px">${Number(m.mem_percent || 0).toFixed(1)}%</div><div class="meter ${m.mem_percent >= 85 ? 'hot' : m.mem_percent >= 60 ? 'warn' : 'ok'}"><i style="width:${Math.min(100, m.mem_percent || 0)}%"></i></div><div class="muted" style="font-size:11px;margin-top:6px">${Number(m.mem_used_gb || 0).toFixed(2)} / ${Number(m.mem_total_gb || 0).toFixed(2)} GB · Swap ${Number(m.swap_percent || 0).toFixed(1)}%</div></div>
          <div class="card tight"><div class="muted" style="font-size:11.5px">GPU 负载</div><div class="mono" style="font-size:26px;font-weight:600;margin:4px 0 8px">${m.gpu ? Number(m.gpu.percent || 0).toFixed(0) + '%' : '—'}</div><div class="meter"><i style="width:${m.gpu ? Math.min(100, m.gpu.percent || 0) : 0}%"></i></div><div class="muted" style="font-size:11px;margin-top:6px">${AL.esc(hw.gpu || '未检测到独立 GPU / NVML')}</div></div>
        </div>
        <div class="card tight mb-16">
          <div class="section-title">分核负载</div>
          <div style="display:flex;gap:4px;align-items:flex-end;height:64px">
            ${(m.cpu_cores || []).map((c) => `<div title="${Number(c).toFixed(1)}%" style="flex:1;max-width:28px;min-width:6px;height:${Math.max(4, Math.min(100, c))}%;background:var(--accent);border-radius:0;opacity:1"></div>`).join('') || '<span class="muted">无分核数据</span>'}
          </div>
        </div>
        <div class="card tight mb-16">
          <div class="section-title">磁盘与实时吞吐</div>
          ${(m.disks || []).map((d) => `<div class="mb-8"><div class="row between" style="font-size:12px;margin-bottom:4px"><span class="mono">${AL.esc(d.mount)} <span class="muted">${AL.esc(d.name || '')}</span></span><span class="mono muted">${Number(d.used_gb || 0).toFixed(1)} / ${Number(d.total_gb || 0).toFixed(1)} GB</span></div><div class="meter ${d.percent >= 90 ? 'hot' : d.percent >= 75 ? 'warn' : 'ok'}"><i style="width:${Math.min(100, d.percent || 0)}%"></i></div></div>`).join('') || '<span class="muted" style="font-size:12.5px">无磁盘数据</span>'}
          <div class="row gap-16 mt-12 muted" style="font-size:12px"><span>网络上行 <b class="mono" style="color:var(--text)">${Number(m.net_up_mbps || 0).toFixed(2)} Mbps</b></span><span>下行 <b class="mono" style="color:var(--text)">${Number(m.net_down_mbps || 0).toFixed(2)} Mbps</b></span><span>运行时长 <b class="mono" style="color:var(--text)">${AL.fmtDuration(m.uptime_sec || 0)}</b></span></div>
        </div>
        ${hwSpecHtml(hw)}`;
    };
    await load();
    const timer = setInterval(load, 2000);
    const mo = new MutationObserver(() => {
      if (!document.body.contains(ov)) {
        clearInterval(timer);
        mo.disconnect();
      }
    });
    mo.observe(document.getElementById('modal-root'), { childList: true });
  }

  function hwSpecHtml(hw) {
    if (!hw) return '';
    return `<div class="card tight"><div class="section-title">静态设备画像</div><dl class="kv" style="grid-template-columns:96px 1fr;font-size:12.5px">
      <dt>主机名</dt><dd>${AL.esc(hw.hostname || '-')}</dd>
      <dt>设备类型</dt><dd>${AL.esc(hw.device_type || '-')}</dd>
      <dt>操作系统</dt><dd>${AL.esc(hw.os_info || '-')}</dd>
      <dt>CPU</dt><dd>${AL.esc(hw.cpu_model || '-')} · ${hw.cpu_cores || '-'} 线程 @ ${hw.cpu_freq_mhz || '-'} MHz</dd>
      <dt>总内存</dt><dd>${hw.mem_total_gb || '-'} GB</dd>
      <dt>GPU</dt><dd>${AL.esc(hw.gpu || '未检测 / 未上报')}</dd>
      <dt>磁盘清单</dt><dd>${(hw.disks || []).map((d) => `${AL.esc(d.mount)} (${Number(d.total_gb || 0).toFixed(0)} GB)`).join(' · ') || '-'}</dd>
      <dt>网络</dt><dd>内网 ${AL.esc(hw.lan_ip || '-')} · NAT ${AL.esc(hw.nat_type || '-')}</dd>
    </dl></div>`;
  }

  // ---------------------------------------------------------------------------
  // Terminal
  // ---------------------------------------------------------------------------
  function b64FromBytes(bytes) {
    let bin = '';
    const chunk = 0x8000;
    for (let i = 0; i < bytes.length; i += chunk) bin += String.fromCharCode.apply(null, bytes.subarray(i, i + chunk));
    return btoa(bin);
  }
  function bytesFromB64(b64) {
    const bin = atob(b64 || '');
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    return bytes;
  }

  AL.renderConsoleTerminal = async function (root) {
    const body = AL.consoleShell(root, 'terminal');
    let keys;
    try { keys = await AL.fetchKeys(true); } catch (e) { body.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`; return; }
    const bound = keys.filter((k) => k.bound);
    const paramKey = AL.query('key');
    const initial = bound.find((k) => k.id === paramKey) || bound.find((k) => k.status === 'online') || bound[0];
    if (!bound.length) {
      body.innerHTML = `<div class="empty-state"><h3>还没有可连接设备</h3><p>先用 Device Key 运行 agentlink setup 与 agentlink start 让设备上线，再回到这里打开 Web Terminal。</p><a class="btn btn-primary" href="#/console/keys">前往生成 Key</a></div>`;
      return;
    }
    body.innerHTML = `
      <div class="term-shell">
        <div class="term-bar">
          <select class="select" id="term-key-select" style="width:auto;min-width:220px;padding:6px 30px 6px 10px;font-size:12.5px">
            ${bound.map((k) => `<option value="${k.id}" ${initial && initial.id === k.id ? 'selected' : ''}>${AL.esc(keyName(k))} · ${AL.esc(k.key_display)} (${AL.statusInfo(k.status).label})</option>`).join('')}
          </select>
          <select class="select" id="term-shell-select" title="选择要在目标设备上打开的终端 / Shell" style="width:auto;min-width:170px;padding:6px 30px 6px 10px;font-size:12.5px" disabled>
            <option value="">检测可用终端…</option>
          </select>
          <span id="term-route"></span>
          <span id="term-status" class="badge badge-gray"><span class="dot"></span>未连接</span>
          <span class="muted mono hide-sm" id="term-latency" style="font-size:11.5px">延迟 —</span>
          <div style="margin-left:auto;display:flex;gap:8px">
            <button class="btn btn-sm btn-primary" id="term-connect-btn">${AL.icon('play', 13)} 连接</button>
            <button class="btn btn-sm" id="term-disconnect-btn">断开</button>
          </div>
        </div>
        <div class="term-body" id="term-body"></div>
        <div id="term-fallback-wrap"></div>
      </div>
      <div class="alert alert-info mt-16" style="font-size:12.5px">${AL.icon('lock', 14)} 终端链路与 Agent 共用同一套加密会话协议：输入输出经服务端网关转发至目标设备 PTY，平台不落盘明文命令输出。支持 Ctrl+C、Tab 补全、resize 自适应与 Vim/Top 等全屏程序；自动检测并切换目标设备上的所有终端 / Shell（Windows：CMD、Windows PowerShell、PowerShell 7+、WSL、Git Bash、MSYS2 Zsh/Fish；Linux / macOS：Bash、Zsh、Fish、sh、Dash、Ksh、Tcsh、Nushell 等）。</div>`;
    const termBody = body.querySelector('#term-body');
    const routeEl = body.querySelector('#term-route');
    const statusEl = body.querySelector('#term-status');
    const latEl = body.querySelector('#term-latency');
    const selectEl = body.querySelector('#term-key-select');
    const shellEl = body.querySelector('#term-shell-select');
    let ws = null, term = null, fit = null, resizeObs = null, sessionKeyId = null;

    const setStatus = (text, cls) => {
      statusEl.className = 'badge ' + (cls || 'badge-gray');
      statusEl.innerHTML = `<span class="dot"></span>${AL.esc(text)}`;
    };
    const routeEst = { lan: '<1 ms', p2p: '~20 ms', public: '~35 ms', relay: '~60 ms' };

    const cleanupTerm = () => {
      if (ws) { try { ws.onclose = null; ws.close(); } catch (_) {} ws = null; }
      if (resizeObs) { resizeObs.disconnect(); resizeObs = null; }
      if (term) { try { term.dispose(); } catch (_) {} term = null; fit = null; }
      document.onkeydown = null;
      const fb = body.querySelector('#term-fallback-wrap'); if (fb) fb.innerHTML = '';
    };
    AL.registerCleanup(cleanupTerm);

    const sendJson = (obj) => { if (ws && ws.readyState === 1) ws.send(JSON.stringify(obj)); };

    const loadShells = async (keyId) => {
      if (!shellEl) return;
      const k = bound.find((x) => x.id === keyId);
      shellEl.disabled = true;
      shellEl.innerHTML = '<option value="">检测可用终端…</option>';
      if (!k || !k.device || !k.device.is_online) {
        shellEl.innerHTML = '<option value="">设备离线</option>';
        return;
      }
      try {
        const res = await AL.api('/api/v1/agent/terminals?key_id=' + encodeURIComponent(keyId));
        const shells = res.shells || [];
        if (!shells.length) {
          shellEl.innerHTML = '<option value="">默认终端（自动）</option>';
          shellEl.disabled = false;
          return;
        }
        shellEl.innerHTML = shells.map((s) => `<option value="${AL.esc(s.id)}" ${s.id === res.default ? 'selected' : ''}>${AL.esc(s.label || s.id)}</option>`).join('');
        shellEl.title = shells.map((s) => `${s.label || s.id} · ${s.path || ''}`).join('\n');
        shellEl.disabled = false;
      } catch (e) {
        shellEl.innerHTML = '<option value="">默认终端（自动检测）</option>';
        shellEl.disabled = false;
      }
    };

    const connect = (keyId) => {
      cleanupTerm();
      const k = bound.find((x) => x.id === keyId);
      if (!k) return;
      if (!k.device || !k.device.is_online) {
        AL.toast('目标设备当前离线，无法打开 Web Terminal', 'err');
        setStatus('设备离线', 'badge-red');
        return;
      }
      sessionKeyId = keyId;
      termBody.innerHTML = '';
      setStatus('连接中…', 'badge-amber');
      const cols = 100, rows = 28;
      const proto = location.protocol === 'https:' ? 'wss://' : 'ws://';
      const chosenShell = shellEl && !shellEl.disabled ? shellEl.value : '';
      const url = `${proto}${location.host}/api/v1/agent/pty?key_id=${encodeURIComponent(keyId)}&cols=${cols}&rows=${rows}${chosenShell ? '&shell=' + encodeURIComponent(chosenShell) : ''}`;
      let xtermReady = !!(window.Terminal && window.FitAddon);
      let fallbackEl = null, fallbackInput = null, fallbackBuf = '';
      if (xtermReady) {
        try {
          term = new window.Terminal({
            cursorBlink: true,
            fontSize: 13,
            fontFamily: '"IBM Plex Mono", "JetBrains Mono", Consolas, monospace',
            theme: { background: '#101114', foreground: '#F5F5F7', cursor: '#0A84FF', selectionBackground: 'rgba(10,132,255,.32)', black: '#101114', red: '#FF453A', green: '#30D158', yellow: '#FFD60A', blue: '#0A84FF', magenta: '#BF5AF2', cyan: '#64D2FF', white: '#F5F5F7', brightBlack: '#8E8E93', brightRed: '#FF6961', brightGreen: '#5DD87D', brightYellow: '#FFE082', brightBlue: '#409CFF', brightMagenta: '#D98CFF', brightCyan: '#8CE6FF', brightWhite: '#FFFFFF' },
            allowProposedApi: true,
            scrollback: 4000,
          });
          fit = new window.FitAddon.FitAddon();
          term.loadAddon(fit);
          term.open(termBody);
          try { fit.fit(); } catch (_) {}
          term.onData((data) => sendJson({ type: 'input', data: b64FromBytes(new TextEncoder().encode(data)) }));
          term.onResize(({ cols: c, rows: r }) => sendJson({ type: 'resize', cols: c, rows: r }));
          resizeObs = new ResizeObserver(() => { try { fit.fit(); } catch (_) {} });
          resizeObs.observe(termBody);
        } catch (e) {
          xtermReady = false;
          term = null;
        }
      }
      if (!xtermReady) {
        fallbackEl = document.createElement('div');
        fallbackEl.className = 'term-fallback';
        fallbackEl.tabIndex = 0;
        termBody.appendChild(fallbackEl);
        const wrap = body.querySelector('#term-fallback-wrap');
        wrap.innerHTML = `<div class="term-fallback-input"><span class="mono" style="color:var(--accent)">$</span><input id="term-fallback-line" placeholder="输入命令后回车发送（简易终端模式）" autocomplete="off"><button class="btn btn-sm" id="term-ctrl-c">Ctrl+C</button><button class="btn btn-sm" id="term-clear">清屏</button></div>`;
        fallbackInput = wrap.querySelector('#term-fallback-line');
        fallbackInput.addEventListener('keydown', (e) => {
          if (e.key === 'Enter') {
            const line = fallbackInput.value + '\r';
            fallbackInput.value = '';
            sendJson({ type: 'input', data: b64FromBytes(new TextEncoder().encode(line)) });
          } else if (e.key === 'c' && e.ctrlKey) {
            sendJson({ type: 'input', data: b64FromBytes(new TextEncoder().encode('\x03')) });
          }
        });
        wrap.querySelector('#term-ctrl-c').addEventListener('click', () => sendJson({ type: 'input', data: b64FromBytes(new TextEncoder().encode('\x03')) }));
        wrap.querySelector('#term-clear').addEventListener('click', () => { fallbackEl.textContent = ''; });
      }
      const writeOut = (b64) => {
        if (xtermReady && term) {
          term.write(bytesFromB64(b64));
        } else if (fallbackEl) {
          const bytes = bytesFromB64(b64);
          fallbackEl.textContent += new TextDecoder().decode(bytes);
          termBody.scrollTop = termBody.scrollHeight;
        }
      };
      try {
        ws = new WebSocket(url);
      } catch (e) {
        setStatus('连接失败', 'badge-red');
        return;
      }
      ws.onopen = () => setStatus('已连接', 'badge-green');
      ws.onmessage = (ev) => {
        let msg;
        try { msg = JSON.parse(ev.data); } catch (_) { return; }
        if (msg.type === 'ready') {
          const r = msg.route || 'relay';
          if (routeEl) routeEl.innerHTML = badgeRoute(r);
          if (latEl) latEl.textContent = '延迟 估算 ' + (routeEst[r] || '~60 ms');
          setStatus('已连接 · 加密会话', 'badge-green');
          if (xtermReady && term) { try { fit.fit(); sendJson({ type: 'resize', cols: term.cols, rows: term.rows }); } catch (_) {} }
          else if (xtermReady && term) term.writeln('\r\n\x1b[36m[AgentLink]\x1b[0m ' + (msg.notice || '已建立加密会话'));
          else if (fallbackEl) fallbackEl.textContent += '\r\n[AgentLink] ' + (msg.notice || '已建立加密会话') + '\r\n';
        } else if (msg.type === 'output') {
          writeOut(msg.data);
        } else if (msg.type === 'exit') {
          setStatus('会话已结束', 'badge-gray');
          if (xtermReady && term) term.writeln('\r\n\x1b[33m[会话已结束 code=' + (msg.code == null ? '-' : msg.code) + ']\x1b[0m');
          else if (fallbackEl) fallbackEl.textContent += '\r\n[会话已结束 code=' + (msg.code == null ? '-' : msg.code) + ']\r\n';
        }
      };
      ws.onerror = () => setStatus('连接异常', 'badge-red');
      ws.onclose = (ev) => {
        if (statusEl.textContent === '连接中…' || statusEl.textContent === '已连接' || statusEl.textContent.startsWith('已连接')) {
          setStatus('已断开', 'badge-gray');
        }
        if (xtermReady && term && ev.code !== 1000) { try { term.writeln('\r\n\x1b[31m[连接已断开]\x1b[0m'); } catch (_) {} }
      };
    };
    body.querySelector('#term-connect-btn').addEventListener('click', () => connect(selectEl.value));
    body.querySelector('#term-disconnect-btn').addEventListener('click', () => { cleanupTerm(); setStatus('未连接', 'badge-gray'); routeEl.innerHTML = ''; latEl.textContent = '延迟 —'; termBody.innerHTML = '<div class="muted" style="padding:18px;font-family:var(--font-mono);font-size:12.5px">已断开连接。选择设备后点击「连接」重新打开加密终端。</div>'; });
    selectEl.addEventListener('change', () => { cleanupTerm(); setStatus('未连接', 'badge-gray'); routeEl.innerHTML = ''; loadShells(selectEl.value); });
    shellEl.addEventListener('change', () => { if (ws && ws.readyState === 1) { connect(selectEl.value); } });
    loadShells(initial.id);
    connect(initial.id);
  };

  // ---------------------------------------------------------------------------
  // ACL
  // ---------------------------------------------------------------------------
  AL.renderConsoleAcl = async function (root) {
    const body = AL.consoleShell(root, 'acl');
    let keys;
    try { keys = await AL.fetchKeys(true); } catch (e) { body.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`; return; }
    if (!keys.length) {
      body.innerHTML = `<div class="empty-state"><h3>还没有设备 Key</h3><p>先生成并绑定设备，再配置来源白名单。</p><a class="btn btn-primary" href="#/console/keys">前往设备与 Key</a></div>`;
      return;
    }
    const paramKey = AL.query('key');
    const initial = keys.find((k) => k.id === paramKey) || keys[0];
    let currentId = initial.id;
    let acl = null;
    const renderPanel = async () => {
      body.innerHTML = `<div class="card mb-16 tight"><div class="row gap-12 wrap"><span class="section-title" style="margin:0">目标设备</span><select class="select" id="acl-key-select" style="width:auto;min-width:260px">${keys.map((k) => `<option value="${k.id}" ${k.id === currentId ? 'selected' : ''}>${AL.esc(keyName(k))} · ${AL.esc(k.key_display)}</option>`).join('')}</select><span class="muted" style="font-size:12px">为这台设备配置「调用来源限制」</span></div></div><div id="acl-body"><div class="card muted">加载中…</div></div>`;
      body.querySelector('#acl-key-select').addEventListener('change', (e) => { currentId = e.target.value; loadAcl(); });
      AL.enhanceSelects(body);
      await loadAcl();
    };
    const loadAcl = async () => {
      const box = body.querySelector('#acl-body');
      try {
        acl = await AL.api(`/api/v1/keys/${currentId}/acl`);
      } catch (e) { box.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`; return; }
      const k = keys.find((x) => x.id === currentId);
      const isList = acl.mode === 'allow_list';
      const names = {};
      keys.forEach((x) => { names[x.id] = `${x.remark || '未命名'} (${x.key_display})`; });
      box.innerHTML = `
        <div class="alert ${isList ? 'alert-warn' : 'alert-info'}" style="font-size:12.5px">
          ${isList ? `${AL.icon('lock', 14)} <b>白名单已开启</b>：只有下方勾选的设备可以调用这台设备。其他来源的请求会被拒绝。` : `${AL.icon('globe', 14)} <b>允许所有来源</b>：持有这台设备 Key 的来源均可调用。仅与可信设备分享 Key，需要限制来源时可开启白名单。`}
        </div>
        <div class="form-row" style="grid-template-columns:1fr 1fr">
          <label class="card tight card-hover" style="cursor:pointer;border-color:${!isList ? 'var(--accent)' : 'var(--border)'}">
            <div class="row gap-8 mb-8"><input type="radio" name="acl-mode" value="allow_all" ${!isList ? 'checked' : ''}><b>允许所有来源</b>${!isList ? '<span class="badge badge-cyan" style="margin-left:auto">当前</span>' : ''}</div>
            <div class="muted" style="font-size:12.5px">不限制调用来源，适合仅与可信环境分享 Key 的场景。</div>
          </label>
          <label class="card tight card-hover" style="cursor:pointer;border-color:${isList ? 'var(--warn)' : 'var(--border)'}">
            <div class="row gap-8 mb-8"><input type="radio" name="acl-mode" value="allow_list" ${isList ? 'checked' : ''}><b>仅允许白名单设备</b>${isList ? '<span class="badge badge-amber" style="margin-left:auto">当前</span>' : ''}</div>
            <div class="muted" style="font-size:12.5px">仅允许勾选且已接入 AgentLink 的设备调用，其他来源会被拒绝。</div>
          </label>
        </div>
        <div class="card tight mt-16" id="acl-candidates">
          <div class="row between mb-12"><div class="section-title" style="margin:0">允许的调用端 Key（勾选你已部署客户端的电脑）</div><span class="muted" style="font-size:11.5px">只能选择当前账号下其他 Key</span></div>
          ${(acl.candidates || []).length ? (acl.candidates || []).map((c) => `<label class="row gap-12" style="padding:10px;border:1px solid var(--border);border-radius:0;margin-bottom:8px;cursor:pointer;background:var(--bg-soft)">
            <input type="checkbox" class="acl-cand" value="${c.id}" ${(acl.allowed_caller_key_ids || []).includes(c.id) ? 'checked' : ''}>
            <div class="grow"><div style="font-weight:500;font-size:13px">${AL.esc(c.remark || c.hostname || '未命名 Key')} <span class="mono muted" style="font-size:11.5px;font-weight:400">${AL.esc(c.key_display)}</span></div><div class="muted" style="font-size:11.5px">${c.hostname ? '主机 ' + AL.esc(c.hostname) + ' · ' : ''}${c.is_online ? '在线' : '离线'} · ${c.status === 'bound' ? '已绑定设备' : '尚未绑定设备'}</div></div>
            ${c.is_online ? '<span class="badge badge-green"><span class="dot"></span>在线</span>' : '<span class="badge badge-gray">离线</span>'}
          </label>`).join('') : '<div class="muted" style="font-size:12.5px;padding:10px 0">当前账号下没有其他可选的调用端 Key。请先在「设备与 Key」中为调用端电脑生成并绑定 Key。</div>'}
        </div>
        <div class="row gap-8 mt-16"><button class="btn btn-primary" id="acl-save-btn">${AL.icon('shield', 15)} 保存访问规则</button><span class="muted" style="font-size:12px">保存后立即生效</span></div>`;
      box.querySelector('#acl-save-btn').addEventListener('click', async () => {
        const mode = box.querySelector('input[name="acl-mode"]:checked').value;
        const allowed = Array.from(box.querySelectorAll('.acl-cand:checked')).map((x) => x.value);
        if (mode === 'allow_list' && !allowed.length) {
          AL.toast('开启白名单模式时至少选择一个允许的调用端 Key', 'err');
          return;
        }
        try {
          await AL.api(`/api/v1/keys/${currentId}/acl`, { method: 'PUT', body: { mode, allowed_caller_key_ids: allowed } });
          AL.toast('ACL 策略已保存并立即生效');
          await refreshAndRerender(root, 'acl');
        } catch (e) { AL.toast(e.message, 'err'); }
      });
    };
    await renderPanel();
  };

  // ---------------------------------------------------------------------------
  // Relay contribution (console)
  // ---------------------------------------------------------------------------
  AL.renderConsoleRelay = async function (root) {
    const body = AL.consoleShell(root, 'relay');
    let data;
    try { data = await AL.api('/api/v1/relay/my'); } catch (e) { body.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`; return; }
    const nodes = data.nodes || [];
    const totalMonth = nodes.reduce((s, n) => s + Number(n.month_contribution || 0), 0);
    const totalToday = nodes.reduce((s, n) => s + Number(n.today_contribution || 0), 0);
    const monthBytes = nodes.reduce((s, n) => s + Number(n.month_valid_bytes || 0), 0);
    body.innerHTML = `
      ${!data.allow_relay ? '<div class="alert alert-warn">当前用户类型未开放中继贡献，请联系管理员调整类型策略。</div>' : ''}
      <div class="stat-grid">
        <div class="stat-card"><div class="sc-label">${AL.icon('router', 14)} 我的中继节点</div><div class="sc-value">${nodes.length}</div><div class="sc-sub">在线 ${nodes.filter((n) => n.status === 'online').length} 个</div></div>
        <div class="stat-card"><div class="sc-label">${AL.icon('activity', 14)} 今日贡献值</div><div class="sc-value" style="color:var(--cyan)">${AL.fmtScore(totalToday)}</div><div class="sc-sub">按有效转发字节实时结算</div></div>
        <div class="stat-card"><div class="sc-label">${AL.icon('chart', 14)} 本月贡献值</div><div class="sc-value">${AL.fmtScore(totalMonth)}</div><div class="sc-sub">参与官网月榜排名</div></div>
        <div class="stat-card"><div class="sc-label">${AL.icon('zap', 14)} 本月有效转发</div><div class="sc-value">${AL.fmtBytes(monthBytes)}</div><div class="sc-sub">已剔除同账号互刷流量</div></div>
      </div>
      <div style="display:grid;grid-template-columns:1.4fr .65fr;gap:18px" class="relay-console-grid">
        <div>
          ${nodes.length ? nodes.map((n) => `
            <div class="card mb-16">
              <div class="row between wrap gap-12 mb-12">
                <div class="row gap-12">
                  <div class="bento-icon" style="--ac:${n.is_official ? 'var(--text)' : AL.congColor(n.congestion_level)};margin:0">${AL.icon('router', 20)}</div>
                  <div><div style="font-weight:600;font-size:15px">${AL.esc(n.node_name)}</div><div class="muted" style="font-size:12px">${AL.esc(n.region_city)}, ${AL.esc(n.region_country)} · ${n.is_official ? '官方节点' : '社区贡献节点'} · ${n.id}</div></div>
                </div>
                <div class="row gap-8">
                  <span class="badge ${n.status === 'online' ? 'badge-green' : 'badge-gray'}"><span class="dot"></span>${n.status === 'online' ? '在线转发中' : n.status === 'disabled' ? '已停用' : '离线'}</span>
                  <span class="badge ${n.congestion_level >= 80 ? 'badge-red' : n.congestion_level >= 45 ? 'badge-amber' : 'badge-green'}">${AL.esc(n.congestion_label)} ${n.congestion_level}%</span>
                </div>
              </div>
              <div class="form-grid-3 mb-16">
                <div><div class="muted" style="font-size:11.5px">实时转发速率 / 带宽上限</div><div class="mono" style="font-size:16px;margin-top:4px">${Number(n.measured_mbps || 0).toFixed(2)} <span class="muted" style="font-size:12px">/ ${Number(n.bandwidth_limit_mbps || 0) > 0 ? Number(n.bandwidth_limit_mbps).toFixed(0) + ' Mbps' : '不限速'}</span></div><div class="meter mt-8 ${n.congestion_level >= 80 ? 'hot' : n.congestion_level >= 45 ? 'warn' : 'ok'}"><i style="width:${Math.min(100, n.congestion_level || 0)}%"></i></div></div>
                <div><div class="muted" style="font-size:11.5px">区域稀缺系数 / 稳定性系数</div><div class="mono" style="font-size:16px;margin-top:4px">× ${Number(n.region_scarcity_factor || 0).toFixed(2)} <span class="muted" style="font-size:12px">/ × ${Number(n.stability_factor || 0).toFixed(2)}</span></div><div class="muted" style="font-size:11.5px;margin-top:6px">稳定在线 ${AL.fmtDuration(n.stable_online_seconds || 0)}</div></div>
                <div><div class="muted" style="font-size:11.5px">今日 / 本月 / 累计贡献值</div><div class="mono" style="font-size:13px;margin-top:4px;line-height:1.9">今日 ${AL.fmtScore(n.today_contribution)}<br>本月 ${AL.fmtScore(n.month_contribution)}<br>累计 ${AL.fmtScore(n.total_contribution)}</div></div>
              </div>
              <div class="row gap-8 wrap">
                <div class="row gap-8 grow" style="min-width:240px"><span class="muted" style="font-size:12px;white-space:nowrap">自定义节点名称</span><input class="input" style="padding:6px 10px;font-size:12.5px" data-relay-name="${n.id}" value="${AL.esc(n.node_name)}" maxlength="32"><button class="btn btn-sm" data-relay-rename="${n.id}">保存</button></div>
                <div class="muted" style="font-size:11.5px">累计转发 ${AL.fmtBytes(n.total_bytes_forwarded)} · 本月有效 ${AL.fmtBytes(n.month_valid_bytes)}</div>
              </div>
            </div>`).join('') : `<div class="empty-state"><h3>你还没有社区中继节点</h3><p>在电脑上运行 CLI 安装向导并在检测到公网/NAT 环境时勾选同意贡献，或在本地面板 / CLI 中执行 <span class="mono">agentlink relay enable</span> 即可自动注册。</p><div class="code-block" style="max-width:420px;margin:0 auto 16px;text-align:left">agentlink relay enable<br>agentlink relay limit 10mbps<br>agentlink relay status</div><a class="btn btn-primary" href="#/download">${AL.icon('download', 15)} 下载并配置 CLI</a></div>`}
        </div>
        <div>
          <div class="card mb-16">
            <div class="section-title">贡献值计算公式</div>
            <div class="code-block" style="font-size:11.5px;margin-bottom:12px">贡献值 = 有效转发字节<br>        × 区域稀缺系数<br>        × 在线稳定性系数</div>
            <div class="muted" style="font-size:12.5px;line-height:1.8">区域稀缺系数：所在地区中继密度越低、需求越高，系数越高（1.0–2.0），鼓励分布式均衡覆盖。在线稳定性系数：基于连续在线时长与可用率动态计算（0.6–1.0），频繁掉线节点系数衰减。</div>
          </div>
          <div class="card mb-16">
            <div class="section-title">防自刷机制</div>
            <ul class="soft" style="font-size:12.5px;padding-left:18px;line-height:1.9;margin:0">${(data.anti_self_rules || []).map((r) => `<li>${AL.esc(r)}</li>`).join('')}</ul>
          </div>
          <div class="card">
            <div class="section-title">中继节点要求</div>
            <p class="muted" style="font-size:12.5px;margin:0 0 10px">公网 IP 或 NAT 端口转发 / DDNS 映射环境；可在本地面板修改节点名称与贡献带宽上限（默认不限速，令牌桶限速）。</p>
            <a class="btn btn-sm btn-block" href="#/relay">查看公开节点地图与排行榜</a>
          </div>
        </div>
      </div>`;
    const g = body.querySelector('.relay-console-grid');
    if (g && window.innerWidth <= 1024) g.style.gridTemplateColumns = '1fr';
    body.querySelectorAll('[data-relay-rename]').forEach((b) => {
      b.addEventListener('click', async () => {
        const id = b.dataset.relayRename;
        const input = body.querySelector(`[data-relay-name="${id}"]`);
        try {
          await AL.api(`/api/v1/relay/my/${id}`, { method: 'PATCH', body: { node_name: input.value.trim() } });
          AL.toast('节点名称已更新，将同步展示于地图与排行榜');
          await AL.renderConsoleRelay(root);
        } catch (e) { AL.toast(e.message, 'err'); }
      });
    });
  };

  // ---------------------------------------------------------------------------
  // Logs
  // ---------------------------------------------------------------------------
  AL.renderConsoleLogs = async function (root) {
    const body = AL.consoleShell(root, 'logs');
    let keys;
    try { keys = await AL.fetchKeys(true); } catch (e) { body.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`; return; }
    const bound = keys.filter((k) => k.bound);
    const paramKey = AL.query('key');
    const initial = bound.find((k) => k.id === paramKey) || bound[0];
    if (!bound.length) {
      body.innerHTML = `<div class="empty-state"><h3>还没有已绑定设备</h3><p>日志存放于各设备本地磁盘，需设备在线时按需拉取。请先完成设备绑定。</p><a class="btn btn-primary" href="#/console/keys">前往设备与 Key</a></div>`;
      return;
    }
    body.innerHTML = `
      <div class="card tight mb-16">
        <div class="row gap-12 wrap">
          <select class="select" id="logs-key" style="width:auto;min-width:240px">${bound.map((k) => `<option value="${k.id}" ${initial && initial.id === k.id ? 'selected' : ''}>${AL.esc(keyName(k))} · ${k.key_display} (${AL.statusInfo(k.status).label})</option>`).join('')}</select>
          <select class="select" id="logs-cat" style="width:auto"><option value="shell">Shell 执行日志</option><option value="acl">ACL 安全日志</option><option value="relay">中继转发日志</option><option value="system">系统运行日志</option></select>
          <input class="input grow" id="logs-query" placeholder="关键字过滤…" style="min-width:160px">
          <button class="btn btn-primary" id="logs-pull">${AL.icon('refresh', 15)} 从设备实时拉取</button>
        </div>
        <div class="muted" style="font-size:11.5px;margin-top:8px">${AL.icon('lock', 12)} 本地优先：Shell 历史与审计日志只保存在设备本地磁盘（自动滚动与保留期清理）；平台不持久化全量 Shell 输出，仅在点击拉取时通过 E2EE 通道实时分页读取。设备离线时无法拉取。</div>
      </div>
      <div id="logs-result"><div class="muted card center" style="padding:36px">选择设备与日志类型后点击「从设备实时拉取」</div></div>`;
    const resultEl = body.querySelector('#logs-result');
    const pull = async () => {
      const keyId = body.querySelector('#logs-key').value;
      const category = body.querySelector('#logs-cat').value;
      const query = body.querySelector('#logs-query').value.trim();
      resultEl.innerHTML = `<div class="card center muted" style="padding:36px">正在通过加密通道从设备本地拉取日志…</div>`;
      try {
        const data = await AL.api(`/api/v1/keys/${keyId}/logs/pull`, { method: 'POST', body: { category, limit: 200, offset: 0, query } });
        const logs = data.logs || [];
        resultEl.innerHTML = `<div class="row between mb-12 wrap gap-8"><div class="row gap-8"><span class="badge badge-cyan">${AL.esc(category)}</span><span class="muted" style="font-size:12.5px">匹配 ${data.total || logs.length} 条 · 最新在前（最多展示 200 条）</span></div><span class="muted" style="font-size:11.5px">${AL.esc(data.note || '')}</span></div>
          ${logs.length ? `<div class="table-wrap"><table class="table"><thead><tr><th style="width:150px">时间</th><th style="width:150px">事件</th><th>详情</th></tr></thead><tbody>
            ${logs.map((e) => {
              const ev = e.event || e.action || e.type || '-';
              const rest = Object.assign({}, e);
              delete rest.ts; delete rest.event; delete rest.action; delete rest.type;
              return `<tr><td class="mono muted" style="font-size:11.5px;white-space:nowrap">${AL.esc(AL.fmtTime(e.ts))}</td><td><span class="badge badge-gray">${AL.esc(ev)}</span></td><td><div class="log-json">${AL.esc(JSON.stringify(rest))}</div></td></tr>`;
            }).join('')}
          </tbody></table></div>` : `<div class="empty-state"><h3>暂无匹配日志</h3><p>该设备本地还没有 ${AL.esc(category)} 日志记录。</p></div>`}`;
      } catch (e) {
        resultEl.innerHTML = `<div class="alert alert-warn">${AL.icon('alert', 15)} ${AL.esc(e.message)}</div>`;
      }
    };
    body.querySelector('#logs-pull').addEventListener('click', pull);
    body.querySelector('#logs-key').addEventListener('change', pull);
    body.querySelector('#logs-cat').addEventListener('change', pull);
    AL.enhanceSelects(body);
    if (AL.query('key')) pull();
  };

  // ---------------------------------------------------------------------------
  // Agent Skill
  // ---------------------------------------------------------------------------
  function skillTemplate(baseUrl, mode) {
    return `你现在拥有通过 AgentLink 远程控制目标电脑完全 Shell 权限的能力。

【接入信息】
- API 地址：${baseUrl}/api/v1/agent/exec
- 目标设备 Key：<填入你的 TARGET_KEY>
- 调用方式：
  - 若你在无客户端环境中运行（仅目标未开启来源白名单时可用）：直接向 API 发送 POST 请求，请求体包含 {"key": "<TARGET_KEY>", "command": "<shell命令>", "timeout_sec": 60}。
  - 若你所在机器已部署 AgentLink CLI 客户端：优先调用本地命令 \`agentlink exec --target <TARGET_KEY> --cmd "<shell命令>"\`，系统将自动按「局域网 → P2P → 单方公网 → 就近 E2EE 中继」链路执行，并自动完成 ACL 身份签名。

【执行准则】
1. 每次只执行完成当前任务所必需的命令，优先使用非交互式参数（如 -y）。
2. 执行删除、格式化、修改系统关键配置或关机等高风险命令前，必须先向用户确认。
3. 根据返回的 exit_code、stdout、stderr 判断执行结果；如遇 ACCOUNT_BANNED 错误，请立即停止重试并将返回的管理员邮箱告知用户以申请解封。
4. 如遇 ACL_CLIENT_REQUIRED 或 ACL_KEY_DENIED 错误，请立即告知用户检查目标设备的访问控制白名单配置。
5. 不要在回复中完整泄露任何设备 Key。`;
  }
  AL.renderConsoleSkill = async function (root) {
    const body = AL.consoleShell(root, 'skill');
    const base = location.origin;
    const tpl = skillTemplate(base, 'both');
    body.innerHTML = `
      <div class="card mb-16">
        <div class="row between wrap gap-12 mb-12">
          <div><div style="font-weight:600;font-size:15px">可直接发给异地 AI Agent 的 Skill / 提示词模板</div><div class="muted" style="font-size:12.5px">复制后把 <span class="mono">&lt;TARGET_KEY&gt;</span> 替换为目标设备的 Device Key 即可使用</div></div>
          <button class="btn btn-primary" id="skill-copy-all">${AL.icon('copy', 15)} 复制完整模板</button>
        </div>
        <div class="code-block" id="skill-preview" style="max-height:460px;overflow-y:auto">${AL.esc(tpl)}</div>
      </div>
      <div class="form-grid-2">
        <div class="card tight">
          <div class="section-title">官方错误码速查</div>
          <table class="table" style="font-size:12.5px"><tbody>
            <tr><td class="mono" style="color:var(--danger)">401 INVALID_KEY</td><td class="muted">Key 不存在或已失效（已重置/删除）</td></tr>
            <tr><td class="mono" style="color:var(--danger)">403 ACCOUNT_BANNED</td><td class="muted">账号已被封禁，响应含 admin_email 供申请解封</td></tr>
            <tr><td class="mono" style="color:var(--danger)">403 ACL_CLIENT_REQUIRED</td><td class="muted">目标开启白名单，禁止未部署客户端的 Agent 直调</td></tr>
            <tr><td class="mono" style="color:var(--danger)">403 ACL_KEY_DENIED</td><td class="muted">调用端 Key 不在目标允许列表或签名无效</td></tr>
            <tr><td class="mono" style="color:var(--danger)">503 DEVICE_OFFLINE</td><td class="muted">目标设备当前离线</td></tr>
          </tbody></table>
        </div>
        <div class="card tight">
          <div class="section-title">HTTP 调用示例（curl）</div>
          <div class="code-block copyable" data-copy="curl -X POST '${base}/api/v1/agent/exec' -H 'Content-Type: application/json' -H 'X-Agent-Key: <TARGET_KEY>' -d '{&quot;key&quot;:&quot;<TARGET_KEY>&quot;,&quot;command&quot;:&quot;uname -a&quot;,&quot;timeout_sec&quot;:60}'" data-copy-msg="curl 示例已复制">curl -X POST '${base}/api/v1/agent/exec' \\
  -H 'Content-Type: application/json' \\
  -H 'X-Agent-Key: &lt;TARGET_KEY&gt;' \\
  -d '{"key":"&lt;TARGET_KEY&gt;","command":"uname -a","timeout_sec":60}'</div>
          <div class="section-title" style="margin-top:16px">已部署客户端时（自动 ACL 签名）</div>
          <div class="code-block copyable" data-copy="agentlink exec --target <TARGET_KEY> --cmd &quot;ls -la /tmp&quot; --timeout 60" data-copy-msg="命令已复制">agentlink exec --target &lt;TARGET_KEY&gt; --cmd "ls -la /tmp" --timeout 60</div>
          <div class="alert alert-info mt-12" style="font-size:12px">CLI 调用会自动携带调用端 Key 与 Ed25519 签名头：<span class="mono">X-Caller-Key / X-Timestamp / X-Nonce / X-Signature</span>，满足 ACL 白名单严格校验。</div>
        </div>
      </div>`;
    body.querySelector('#skill-copy-all').addEventListener('click', () => AL.copy(tpl, 'Skill 模板已复制'));
    body.querySelectorAll('[data-copy]').forEach((b) => b.addEventListener('click', () => AL.copy(b.dataset.copy, b.dataset.copyMsg)));
  };

  // ---------------------------------------------------------------------------
  // Announcements
  // ---------------------------------------------------------------------------
  AL.renderConsoleAnnouncements = async function (root) {
    const body = AL.consoleShell(root, 'announcements');
    let data;
    try { data = await AL.api('/api/v1/announcements'); } catch (e) { body.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`; return; }
    const list = data.announcements || [];
    const catMap = { system: '系统公告', release: '版本更新', maintenance: '维护通知', relay: '中继动态', security: '安全提醒' };
    body.innerHTML = list.length
      ? list.map((a) => `<div class="card mb-16" data-ann-id="${a.id}">
          <div class="row between wrap gap-8 mb-8">
            <div class="row gap-8">${levelBadge(a.level)}<span class="badge badge-gray">${AL.esc(catMap[a.category] || a.category)}</span>${a.is_pinned ? '<span class="badge badge-cyan">置顶</span>' : ''}${a.is_read ? '' : '<span class="badge badge-amber">未读</span>'}</div>
            <span class="muted" style="font-size:12px">${AL.fmtTime(a.publish_at || a.created_at)}</span>
          </div>
          <h3 style="margin:0 0 10px;font-size:16px">${AL.esc(a.title)}</h3>
          <div class="md-body">${AL.md(a.content_md || '', { escape: false })}</div>
          ${a.is_read ? '' : `<button class="btn btn-sm mt-12" data-ann-read="${a.id}">${AL.icon('check', 13)} 标记为已读</button>`}
        </div>`).join('')
      : `<div class="empty-state"><h3>暂无公告</h3><p>有新的系统公告或安全提醒时会出现在这里。</p></div>`;
    body.querySelectorAll('[data-ann-read]').forEach((b) => {
      b.addEventListener('click', async () => {
        try {
          await AL.api(`/api/v1/announcements/${b.dataset.annRead}/read`, { method: 'POST' });
          AL.toast('已标记为已读');
          AL.state.unread = Math.max(0, (AL.state.unread || 1) - 1);
          await AL.renderConsoleAnnouncements(root);
        } catch (e) { AL.toast(e.message, 'err'); }
      });
    });
    // auto mark unread info as read? leave manual
  };

  // ---------------------------------------------------------------------------
  // Security / account
  // ---------------------------------------------------------------------------
  AL.renderConsoleSecurity = async function (root) {
    const body = AL.consoleShell(root, 'security');
    let me, emails, oauth, sessions, site;
    try {
      const [meRes, emailsRes, oauthRes, sessionsRes, siteRes] = await Promise.all([AL.api('/api/v1/auth/me'), AL.api('/api/v1/account/emails'), AL.api('/api/v1/account/oauth'), AL.api('/api/v1/account/sessions'), AL.loadSite()]);
      me = meRes.user; emails = emailsRes; oauth = oauthRes; sessions = sessionsRes; site = siteRes;
      AL.state.csrf = meRes.csrf_token;
    } catch (e) {
      body.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`;
      return;
    }
    const av = me.avatar_url ? `<img src="${AL.esc(me.avatar_url)}" alt="">` : AL.esc((me.nickname || 'U').slice(0, 1));
    const capOn = site.captcha_enabled !== false;
    const emailVerifyOn = site.email_verification_enabled !== false;
    body.innerHTML = `
      <div class="form-grid-2" style="align-items:start">
        <div>
          <div class="card mb-16">
            <div class="section-title">个人资料</div>
            <div class="row gap-16 mb-16">
              <div class="avatar lg" id="avatar-preview">${av}</div>
              <div class="grow">
                <div class="muted profile-avatar-label">个人头像</div>
                <div class="row gap-8 wrap profile-avatar-actions"><label class="btn btn-sm file-picker">${AL.icon('plus', 14)} 选择图片<input type="file" id="avatar-file" accept="image/png,image/jpeg,image/webp"></label><button class="btn btn-sm" id="avatar-upload">上传头像</button></div>
                <div class="hint">PNG、JPEG 或 WebP，最大 2MB</div>
              </div>
            </div>
            <div class="field"><label>昵称（2–24 字符）</label><input class="input" id="prof-nickname" value="${AL.esc(me.nickname || '')}" maxlength="24"></div>
            <div class="field"><label>个人简介</label><textarea class="input" id="prof-bio" rows="3" maxlength="200" style="min-height:70px;font-family:var(--font-sans);font-size:13px">${AL.esc(me.bio || '')}</textarea></div>
            <label class="switch mb-16"><input type="checkbox" id="prof-hide" ${me.hide_on_leaderboard ? 'checked' : ''}><span class="track"></span><span>在贡献值排行榜中匿名展示（隐藏昵称与头像）</span></label>
            <button class="btn btn-primary" id="prof-save">保存个人资料</button>
          </div>

          <div class="card mb-16">
            <div class="section-title">绑定邮箱（主邮箱 + 备用邮箱）</div>
            <div id="email-list">${(emails.emails || []).map((em) => `<div class="row between gap-8" style="padding:9px 0;border-bottom:1px solid var(--border)">
              <div class="row gap-8"><span class="mono" style="font-size:12.5px">${AL.esc(em.email)}</span>${em.is_primary ? '<span class="badge badge-cyan">主邮箱</span>' : '<span class="badge badge-gray">备用</span>'}${em.verified ? '<span class="badge badge-green">已验证</span>' : ''}</div>
              <div class="row gap-6">${em.is_primary ? '' : `<button class="btn btn-sm" data-email-primary="${em.id}">设为主邮箱</button><button class="btn btn-sm btn-danger" data-email-remove="${em.id}" data-email-text="${AL.esc(em.email)}">解绑</button>`}</div>
            </div>`).join('')}</div>
            <div class="mt-16">
              <div class="section-title" style="margin-bottom:8px">绑定新邮箱</div>
              ${emailVerifyOn ? `
              <div class="row gap-8 wrap"><input class="input grow" id="bind-email-input" type="email" placeholder="新邮箱（须在知名邮箱白名单内）" style="min-width:180px"><button class="btn" id="bind-email-send">发送验证码</button></div>
              ${capOn ? '<div id="bind-email-captcha" class="mt-12"></div>' : ''}
              <div id="bind-email-msg"></div>
              <div class="row gap-8 mt-12"><input class="input mono" id="bind-email-code" maxlength="6" placeholder="6 位邮箱验证码" style="max-width:180px"><button class="btn btn-primary" id="bind-email-verify">验证并绑定</button></div>` : `
              <div class="alert alert-info" style="font-size:12.5px">当前已关闭邮箱验证码验证，输入新邮箱即可直接绑定（仍会校验邮箱白名单与占用情况）。</div>
              <div class="row gap-8 wrap"><input class="input grow" id="bind-email-input" type="email" placeholder="新邮箱（须在知名邮箱白名单内）" style="min-width:180px"><button class="btn btn-primary" id="bind-email-verify">绑定邮箱</button></div>
              <div id="bind-email-msg"></div>`}
            </div>
          </div>

          <div class="card">
            <div class="section-title">修改密码</div>
            <div class="alert alert-info" style="font-size:12.5px">修改密码后，当前设备之外的其余登录会话将全部失效。</div>
            <div class="field"><label>当前密码</label><input class="input" id="pw-old" type="password" autocomplete="current-password"></div>
            <div class="field"><label>新密码</label><input class="input" id="pw-new" type="password" autocomplete="new-password"><div class="hint">需 10–64 位，至少含 3 类字符，禁止弱密码/连续序列/邮箱前缀</div></div>
            <div class="field"><label>确认新密码</label><input class="input" id="pw-new2" type="password" autocomplete="new-password"></div>
            <button class="btn btn-primary" id="pw-save">更新密码</button>
          </div>
        </div>

        <div>
          <div class="card mb-16">
            <div class="section-title">第三方账号绑定</div>
            ${(oauth.providers || []).map((p) => {
              const label = p.provider === 'github' ? 'GitHub' : 'LinuxDo';
              const acc = (oauth.accounts || []).find((a) => a.provider === p.provider);
              return `<div class="row between gap-8" style="padding:10px 0;border-bottom:1px solid var(--border)">
                <div><div style="font-weight:500;font-size:13px">${label}</div><div class="muted" style="font-size:11.5px">${acc ? '已绑定 @' + AL.esc(acc.provider_username || '') : p.enabled ? '未绑定 · 支持快捷登录' : '后台未启用该登录方式'}</div></div>
                <div>${p.bound ? `<button class="btn btn-sm btn-danger" data-oauth-unbind="${p.provider}">解绑</button>` : p.enabled ? `<a class="btn btn-sm" href="/api/v1/auth/oauth/${p.provider}/start?bind=1">${AL.icon('link', 13)} 绑定</a>` : '<span class="badge badge-gray">未启用</span>'}</div>
              </div>`;
            }).join('')}
            <p class="muted mt-12" style="font-size:11.5px;margin-bottom:0">解绑时系统会校验账号至少保留一种可用登录方式；同一第三方账号仅允许绑定一个平台用户。</p>
          </div>
          <div class="card mb-16">
            <div class="section-title">账号信息</div>
            <dl class="kv" style="grid-template-columns:86px 1fr;font-size:12.5px">
              <dt>账号 ID</dt><dd class="mono">${AL.esc(me.id)}</dd>
              <dt>主邮箱</dt><dd class="mono">${AL.esc(me.email)}</dd>
              <dt>角色</dt><dd>${me.role === 'superadmin' ? '超级管理员' : me.role === 'admin' ? '管理员' : '普通用户'}</dd>
              <dt>用户类型</dt><dd>${AL.esc((me.user_type && me.user_type.name) || '-')}${me.user_type && me.user_type.allow_relay ? ' · 可贡献中继' : ''}</dd>
              <dt>API 速率</dt><dd>${me.user_type && me.user_type.api_rpm > 0 ? me.user_type.api_rpm + ' 次/分钟' : '无限制'}</dd>
              <dt>单次超时</dt><dd>${me.user_type && me.user_type.max_exec_timeout_sec > 0 ? me.user_type.max_exec_timeout_sec + ' 秒' : '管理员无上限'}</dd>
              <dt>注册时间</dt><dd>${AL.fmtTime(me.created_at)}</dd>
            </dl>
          </div>
          <div class="card">
            <div class="section-title">活跃登录会话</div>
            ${(sessions.sessions || []).map((s) => `<div style="padding:8px 0;border-bottom:1px solid var(--border);font-size:12px">
              <div class="row between"><span class="mono">${AL.esc(s.ip || '-')}</span>${s.current ? '<span class="badge badge-green">当前会话</span>' : ''}</div>
              <div class="muted" style="font-size:11px;margin-top:2px;word-break:break-all">${AL.esc(s.user_agent || '未知终端')}</div>
              <div class="muted" style="font-size:11px">登录于 ${AL.fmtTime(s.created_at)} · 过期 ${AL.fmtTime(s.expires_at)}</div>
            </div>`).join('')}
          </div>
        </div>
      </div>`;
    const g = body.querySelector('.form-grid-2');
    if (g && window.innerWidth <= 900) g.style.gridTemplateColumns = '1fr';

    body.querySelector('#prof-save').addEventListener('click', async () => {
      try {
        await AL.api('/api/v1/account/profile', { method: 'PUT', body: { nickname: body.querySelector('#prof-nickname').value.trim(), bio: body.querySelector('#prof-bio').value.trim(), hide_on_leaderboard: body.querySelector('#prof-hide').checked } });
        AL.toast('个人资料已保存');
        await AL.refreshMe();
        AL.rerender();
      } catch (e) { AL.toast(e.message, 'err'); }
    });
    body.querySelector('#avatar-upload').addEventListener('click', async () => {
      const input = body.querySelector('#avatar-file');
      if (!input.files || !input.files[0]) { AL.toast('请先选择头像图片', 'err'); return; }
      const fd = new FormData();
      fd.append('file', input.files[0]);
      const btn = body.querySelector('#avatar-upload');
      btn.disabled = true; btn.textContent = '上传中…';
      try {
        const res = await AL.api('/api/v1/account/avatar', { method: 'POST', body: fd });
        AL.toast('头像已更新');
        body.querySelector('#avatar-preview').innerHTML = `<img src="${AL.esc(res.avatar_url)}?t=${Date.now()}" alt="">`;
        await AL.refreshMe();
      } catch (e) { AL.toast(e.message, 'err'); }
      btn.disabled = false; btn.textContent = '上传头像';
    });

    // Email management
    let bindCaptchaToken = '';
    let bindWidget = null;
    if (capOn && emailVerifyOn && body.querySelector('#bind-email-captcha')) {
      bindWidget = AL.mountCaptcha(body.querySelector('#bind-email-captcha'), 'bind_email', (tok) => { bindCaptchaToken = tok; });
    }
    const bindMsg = body.querySelector('#bind-email-msg');
    const bindSendBtn = body.querySelector('#bind-email-send');
    if (bindSendBtn) bindSendBtn.addEventListener('click', async () => {
      const email = body.querySelector('#bind-email-input').value.trim();
      if (!email) { AL.toast('请输入要绑定的邮箱', 'err'); return; }
      if (capOn && !bindCaptchaToken) { AL.toast('请先完成滑块人机验证', 'err'); return; }
      try {
        const res = await AL.api('/api/v1/account/emails/request', { method: 'POST', body: { email, captcha_token: bindCaptchaToken } });
        bindMsg.innerHTML = `<div class="alert alert-success mt-12" style="font-size:12.5px">${AL.esc(res.message || '验证码已发送')}${res.dev_code ? `<br>本次验证码：<b class="mono" style="font-size:15px;letter-spacing:2px">${AL.esc(res.dev_code)}</b>` : ''}</div>`;
        if (bindWidget) { bindCaptchaToken = ''; bindWidget.reset(); }
      } catch (e) { bindMsg.innerHTML = `<div class="alert alert-error mt-12" style="font-size:12.5px">${AL.esc(e.message)}</div>`; if (bindWidget) { bindCaptchaToken = ''; bindWidget.reset(); } }
    });
    body.querySelector('#bind-email-verify').addEventListener('click', async () => {
      const email = body.querySelector('#bind-email-input').value.trim();
      if (!email) { AL.toast('请输入要绑定的邮箱', 'err'); return; }
      const codeEl = body.querySelector('#bind-email-code');
      const bodyPayload = { email };
      if (codeEl) {
        const code = codeEl.value.trim();
        if (!code) { AL.toast('请输入邮箱验证码', 'err'); return; }
        bodyPayload.code = code;
      }
      try {
        await AL.api('/api/v1/account/emails/verify', { method: 'POST', body: bodyPayload });
        AL.toast('新邮箱绑定成功');
        await AL.renderConsoleSecurity(root);
      } catch (e) { bindMsg.innerHTML = `<div class="alert alert-error mt-12" style="font-size:12.5px">${AL.esc(e.message)}</div>`; }
    });
    body.querySelectorAll('[data-email-primary]').forEach((b) => b.addEventListener('click', async () => {
      try {
        await AL.api(`/api/v1/account/emails/${b.dataset.emailPrimary}/primary`, { method: 'POST' });
        AL.toast('主邮箱已切换');
        await AL.refreshMe(); await AL.renderConsoleSecurity(root);
      } catch (e) { AL.toast(e.message, 'err'); }
    }));
    body.querySelectorAll('[data-email-remove]').forEach((b) => b.addEventListener('click', () => {
      const ov = AL.modal(`<div class="modal-head"><h3>解绑邮箱</h3><button class="modal-close" data-close>×</button></div>
        <div class="alert alert-warn">即将解绑备用邮箱 <b class="mono">${AL.esc(b.dataset.emailText)}</b>。请输入当前密码以验证身份（账号至少需保留一种可用登录方式）。</div>
        <div class="field"><label>当前密码</label><input class="input" id="rm-email-pw" type="password"></div>
        <div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-danger grow" id="rm-email-ok">确认解绑</button></div>`);
      ov.querySelector('#rm-email-ok').addEventListener('click', async () => {
        try {
          await AL.api(`/api/v1/account/emails/${b.dataset.emailRemove}/remove`, { method: 'POST', body: { password: ov.querySelector('#rm-email-pw').value } });
          ov.remove(); AL.toast('邮箱已解绑'); await AL.renderConsoleSecurity(root);
        } catch (e) { AL.toast(e.message, 'err'); }
      });
    }));
    body.querySelector('#pw-save').addEventListener('click', async () => {
      const old_password = body.querySelector('#pw-old').value;
      const new_password = body.querySelector('#pw-new').value;
      const new_password2 = body.querySelector('#pw-new2').value;
      if (new_password !== new_password2) { AL.toast('两次输入的新密码不一致', 'err'); return; }
      try {
        const res = await AL.api('/api/v1/account/password', { method: 'PUT', body: { old_password, new_password } });
        AL.toast(res.message || '密码已更新');
        body.querySelector('#pw-old').value = ''; body.querySelector('#pw-new').value = ''; body.querySelector('#pw-new2').value = '';
      } catch (e) { AL.toast(e.message, 'err'); }
    });
    body.querySelectorAll('[data-oauth-unbind]').forEach((b) => b.addEventListener('click', async () => {
      try {
        await AL.api(`/api/v1/account/oauth/${b.dataset.oauthUnbind}`, { method: 'DELETE' });
        AL.toast('已解绑第三方账号');
        await AL.renderConsoleSecurity(root);
      } catch (e) { AL.toast(e.message, 'err'); }
    }));
  };
})();
