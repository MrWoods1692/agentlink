(function () {
  const AL = (window.AL = window.AL || {});

  const TABS = [
    ['overview', '概览', 'chart'],
    ['users', '用户管理', 'users'],
    ['registrations', '注册审批', 'user'],
    ['announcements', '公告管理', 'bell'],
    ['settings', '站点配置', 'settings'],
    ['pages', '页面 CMS', 'layers'],
    ['types', '用户类型', 'package'],
    ['relays', '中继节点', 'router'],
    ['audit', '审计日志', 'file'],
  ];
  const TAB_TITLES = {
    overview: ['管理后台', '全站用户、设备与中继网络概览'],
    users: ['用户管理', '查看与管理用户、封禁状态及角色'],
    registrations: ['注册审批', '审核新的账号注册申请'],
    announcements: ['公告管理', '发布与管理全站公告'],
    settings: ['站点配置', '站点信息、注册规则与下载配置'],
    pages: ['页面 CMS', '编辑官网页面的信息区块'],
    types: ['用户类型', '管理用户类型与权限策略'],
    relays: ['中继节点', '管理官方与社区中继节点'],
    audit: ['审计日志', '查看管理员操作与安全事件'],
  };

  function adminShell(tab) {
    const me = AL.state.me || {};
    const t = TAB_TITLES[tab] || ['管理后台', ''];
    return `<div class="console-shell">
      <aside class="sidebar" id="console-sidebar">
        <div class="sidebar-brand"><a class="brand" href="#/">${AL.brandMark()}<span>管理后台</span></a><button class="btn btn-icon btn-ghost sidebar-close" type="button" aria-label="收起导航">${AL.icon('x', 18)}</button></div>
        <div class="sidebar-nav">
          <div class="sidebar-label">管理后台</div>
          ${TABS.map(([id, label, icon]) => `<a class="side-link ${tab === id ? 'active' : ''}" href="#/admin/${id}">${AL.icon(icon, 17)}<span>${label}</span></a>`).join('')}
          <div class="sidebar-label">快捷入口</div>
          <a class="side-link" href="#/console">${AL.icon('home', 17)}<span>返回用户控制台</span></a>
          <a class="side-link" href="#/relay">${AL.icon('globe', 17)}<span>公开中继网络</span></a>
        </div>
        <div class="sidebar-foot">${me.role === 'superadmin' ? '超级管理员 · 无限制策略' : '管理员'} · ${AL.esc(me.nickname || '')}</div>
      </aside>
      <button class="sidebar-overlay" type="button" aria-label="收起导航" hidden></button>
      <div class="console-main">
        <div class="console-topbar">
          <button class="btn btn-icon btn-ghost mobile-menu-btn" id="console-menu-btn" style="display:none">${AL.icon('menu', 18)}</button>
          <div class="page-title">${AL.esc(t[0])}</div>
          <div style="margin-left:auto;display:flex;align-items:center;gap:8px">
            ${AL.theme.buttonHtml()}
            <a class="user-chip" href="#/console/security"><span class="avatar">${AL.esc((me.nickname || 'A').slice(0, 1))}</span><span class="hide-sm">${AL.esc(me.nickname || '')}</span></a>
          </div>
        </div>
        <div class="console-content">
          <div class="page-head"><div><h2>${AL.esc(t[0])}</h2><p>${AL.esc(t[1])}</p></div></div>
          <div id="admin-body"><div class="card muted center" style="padding:40px">加载中…</div></div>
        </div>
      </div>
    </div>`;
  }

  AL.renderAdmin = async function (root, tab) {
    if (!AL.state.me) await AL.refreshMe();
    const me = AL.state.me;
    if (!me) { location.hash = '#/login'; return; }
    if (me.role !== 'admin' && me.role !== 'superadmin') {
      AL.toast('需要管理员权限', 'err');
      location.hash = '#/console';
      return;
    }
    const t = TABS.some((x) => x[0] === tab) ? tab : 'overview';
    root.innerHTML = adminShell(t);
    AL.bindMobileSidebar(root);
    root.querySelectorAll('[data-theme-toggle]').forEach((b) => b.addEventListener('click', () => AL.theme.toggle()));
    const body = root.querySelector('#admin-body');
    try {
      if (t === 'overview') await renderOverview(body);
      else if (t === 'users') await renderUsers(body, root);
      else if (t === 'registrations') await renderRegistrations(body, root);
      else if (t === 'announcements') await renderAnnouncements(body, root);
      else if (t === 'settings') await renderSettings(body, root);
      else if (t === 'pages') await renderPages(body, root);
      else if (t === 'types') await renderTypes(body, root);
      else if (t === 'relays') await renderRelays(body);
      else if (t === 'audit') await renderAudit(body);
    } catch (e) {
      body.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`;
    }
    AL.enhanceSelects(body);
  };

  // ---------------------------------------------------------------------------
  // Overview
  // ---------------------------------------------------------------------------
  async function renderOverview(body) {
    const d = await AL.api('/api/v1/admin/overview');
    const trend = d.traffic_trend || [];
    const maxValid = Math.max(1, ...trend.map((t) => Number(t.valid_bytes || 0)));
    const chart = trend.length
      ? `<svg viewBox="0 0 ${trend.length * 62 + 20} 190" xmlns="http://www.w3.org/2000/svg">
          ${trend.map((t, i) => {
            const h = Math.max(4, (Number(t.valid_bytes || 0) / maxValid) * 130);
            const x = 12 + i * 62;
            const rawH = Math.max(2, (Number(t.raw_bytes || 0) / maxValid) * 130);
            return `<g>
              <rect x="${x}" y="${150 - rawH}" width="22" height="${rawH}" fill="var(--panel-3)"/>
              <rect x="${x + 8}" y="${162 - h}" width="22" height="${h}" fill="var(--accent)"/>
              <text x="${x + 11}" y="178" font-size="9" fill="var(--muted)" text-anchor="middle" font-family="monospace">${AL.esc((t.date || '').slice(5))}</text>
              <text x="${x + 19}" y="${148 - h - 5}" font-size="9" fill="var(--text)" text-anchor="middle" font-family="ui-monospace, monospace">${(Number(t.valid_bytes || 0) / 1e9).toFixed(1)}G</text>
            </g>`;
          }).join('')}
        </svg>`
      : '<div class="muted center" style="padding:36px">暂无流量数据</div>';
    body.innerHTML = `
      <div class="stat-grid">
        <div class="stat-card"><div class="sc-label">${AL.icon('users', 14)} 全站用户</div><div class="sc-value">${d.total_users}</div><div class="sc-sub">封禁 ${d.banned_users} · 管理员 ${d.admins}</div></div>
        <div class="stat-card"><div class="sc-label">${AL.icon('key', 14)} 设备 Key</div><div class="sc-value">${d.bound_keys}<span class="muted" style="font-size:14px;font-weight:400"> / ${d.total_keys}</span></div><div class="sc-sub">在线设备 ${d.online_devices} 台</div></div>
        <div class="stat-card"><div class="sc-label">${AL.icon('router', 14)} 在线中继节点</div><div class="sc-value">${d.online_relays}</div><div class="sc-sub">官方 ${d.official_relays} · 社区 ${d.community_relays}</div></div>
        <div class="stat-card"><div class="sc-label">${AL.icon('activity', 14)} 中继实时总带宽</div><div class="sc-value" style="color:var(--cyan)">${Number(d.relay_bandwidth_mbps || 0).toFixed(1)}<span class="muted" style="font-size:13px;font-weight:400"> Mbps</span></div><div class="sc-sub">当前在线中继汇总</div></div>
      </div>
      ${Number(d.pending_registrations || 0) > 0 ? `<a class="card tight mb-16 alert-card" href="#/admin/registrations" style="display:flex;align-items:center;gap:10px;text-decoration:none;color:inherit">
        <span class="badge badge-amber"><span class="dot"></span>${d.pending_registrations} 条待审批</span>
        <span class="grow" style="font-size:13px">有新的账号注册申请等待处理</span>
        <span class="muted" style="font-size:12px">去审批 →</span>
      </a>` : ''}
      <div class="dashboard-grid mb-16">
        <div class="card">
          <div class="section-title">设备健康</div>
          <div class="dashboard-ring-row">${AL.donut([
            { label: '在线', value: d.online_devices, color: 'var(--success)' },
            { label: '离线', value: Math.max(0, d.bound_keys - d.online_devices), color: 'var(--border-strong)' },
          ], { label: '绑定设备', value: d.bound_keys })}${AL.chartLegend([{ label: '设备在线', value: d.online_devices, color: 'var(--success)' }, { label: '未绑定 Key', value: Math.max(0, d.total_keys - d.bound_keys), color: 'var(--border-strong)' }])}</div>
        </div>
        <div class="card dashboard-span-2">
          <div class="row between mb-12"><div class="section-title" style="margin:0">14 天流量</div><span class="muted" style="font-size:12px">有效转发</span></div>
          ${AL.sparkline(trend.map((t) => Number(t.valid_bytes || 0) / 1e9), { labels: trend.map((t) => t.date), color: 'var(--primary)', label: '近 14 天有效转发（GB）' })}
        </div>
        <div class="card">
          <div class="section-title">中继可用性</div>
          <div class="dashboard-ring-row">${AL.donut([
            { label: '在线', value: d.online_relays, color: 'var(--primary)' },
            { label: '离线', value: Math.max(0, d.official_relays + d.community_relays - d.online_relays), color: 'var(--border-strong)' },
          ], { label: '中继节点', value: d.official_relays + d.community_relays })}${AL.chartLegend([{ label: '官方', value: d.official_relays, color: 'var(--primary)' }, { label: '社区', value: d.community_relays, color: 'var(--success)' }])}</div>
        </div>
      </div>
      <div style="display:grid;grid-template-columns:1.3fr .7fr;gap:18px" class="adm-ov-grid">
        <div class="card">
          <div class="row between mb-12"><div class="section-title" style="margin:0">近 14 天转发流量趋势</div><div class="legend" style="margin:0"><span><i style="background:var(--accent)"></i>有效转发</span><span><i style="background:var(--panel-3)"></i>原始流量</span></div></div>
          <div class="chart-box">${chart}</div>
        </div>
        <div class="card">
          <div class="row between mb-12"><div class="section-title" style="margin:0">最近审计事件</div><a class="muted" style="font-size:12px" href="#/admin/audit">全部</a></div>
          <div style="display:flex;flex-direction:column;gap:8px">
            ${(d.recent_audit || []).slice(0, 8).map((a) => `<div class="row gap-8" style="font-size:12px;padding-bottom:8px;border-bottom:1px solid var(--border)">
              <span class="badge badge-gray mono" style="font-size:10.5px">${AL.esc(a.action)}</span>
              <span class="grow muted" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${AL.esc(a.actor_nickname || '系统')} · ${AL.esc(a.target_id || '')}</span>
              <span class="muted" style="font-size:11px;white-space:nowrap">${AL.timeAgo(a.created_at)}</span>
            </div>`).join('') || '<span class="muted">暂无记录</span>'}
          </div>
        </div>
      </div>`;
    const g = body.querySelector('.adm-ov-grid');
    if (g && window.innerWidth <= 1024) g.style.gridTemplateColumns = '1fr';
  }

  // ---------------------------------------------------------------------------
  // Users
  // ---------------------------------------------------------------------------
  const usersState = { q: '', status: '', user_type_id: '', page: 1, per_page: 20, types: [] };
  async function renderUsers(body, root) {
    try {
      const t = await AL.api('/api/v1/admin/user-types');
      usersState.types = t.user_types || [];
    } catch (_) { usersState.types = []; }
    body.innerHTML = `
      <div class="card tight mb-16">
        <div class="row gap-8 wrap">
          <input class="input" id="user-q" placeholder="搜索昵称 / 邮箱…" value="${AL.esc(usersState.q)}" style="max-width:220px">
          <select class="select" id="user-status" style="width:auto"><option value="">全部状态</option><option value="active" ${usersState.status === 'active' ? 'selected' : ''}>正常</option><option value="banned" ${usersState.status === 'banned' ? 'selected' : ''}>已封禁</option></select>
          <select class="select" id="user-type-filter" style="width:auto"><option value="">全部用户类型</option>${usersState.types.map((t) => `<option value="${t.id}" ${String(usersState.user_type_id) === String(t.id) ? 'selected' : ''}>${AL.esc(t.name)}</option>`).join('')}</select>
          <button class="btn btn-primary btn-sm" id="user-search-btn">${AL.icon('search', 14)} 检索</button>
        </div>
      </div>
      <div id="users-table"><div class="card muted center">加载中…</div></div>`;
    const load = async () => {
      const box = body.querySelector('#users-table');
      const params = new URLSearchParams({ q: usersState.q, status: usersState.status, user_type_id: usersState.user_type_id, page: String(usersState.page), per_page: String(usersState.per_page) });
      const data = await AL.api('/api/v1/admin/users?' + params.toString());
      const list = data.users || [];
      box.innerHTML = `
        <div class="table-wrap"><table class="table">
          <thead><tr><th>用户</th><th>类型 / 角色</th><th>状态</th><th>Key / 中继</th><th>注册时间</th><th style="width:240px">操作</th></tr></thead>
          <tbody>
            ${list.map((u) => `<tr>
              <td><div style="font-weight:500">${AL.esc(u.nickname)} ${u.role !== 'user' ? `<span class="badge ${u.role === 'superadmin' ? 'badge-indigo' : 'badge-cyan'}" style="font-size:10px">${u.role === 'superadmin' ? '超级管理员' : '管理员'}</span>` : ''}</div><div class="mono muted" style="font-size:11.5px">${AL.esc(u.email)}</div></td>
              <td><span class="badge badge-gray">${AL.esc(u.user_type?.name || '-')}</span></td>
              <td>${u.status === 'banned' ? `<span class="badge badge-red"><span class="dot"></span>已封禁</span>${u.banned_until ? `<div class="muted" style="font-size:10.5px;margin-top:3px">至 ${AL.fmtTime(u.banned_until)}</div>` : '<div class="muted" style="font-size:10.5px;margin-top:3px">永久</div>'}` : '<span class="badge badge-green"><span class="dot"></span>正常</span>'}</td>
              <td class="mono" style="font-size:12px">${u.key_count} Key · ${u.relay_count} 中继</td>
              <td class="muted" style="font-size:12px">${AL.fmtTime(u.created_at)}</td>
              <td><div class="row gap-6 wrap">
                <button class="btn btn-sm" data-u-detail="${u.id}">详情</button>
                ${u.status === 'banned' ? `<button class="btn btn-sm" data-u-unban="${u.id}">解封</button>` : `<button class="btn btn-sm btn-danger" data-u-ban="${u.id}">封禁</button>`}
                <button class="btn btn-sm" data-u-kick="${u.id}">踢下线</button>
              </div></td>
            </tr>`).join('') || '<tr><td colspan="6" class="muted center" style="padding:36px">没有匹配的用户</td></tr>'}
          </tbody>
        </table></div>
        <div class="pagination"><span>共 ${data.total} 条 · 第 ${data.page} 页</span><button class="btn btn-sm" id="users-prev" ${usersState.page <= 1 ? 'disabled' : ''}>上一页</button><button class="btn btn-sm" id="users-next" ${usersState.page * usersState.per_page >= data.total ? 'disabled' : ''}>下一页</button></div>`;
      box.querySelectorAll('[data-u-detail]').forEach((b) => b.addEventListener('click', () => openUserDetail(b.dataset.uDetail, () => renderUsers(body, root))));
      box.querySelectorAll('[data-u-ban]').forEach((b) => b.addEventListener('click', () => openBanModal(b.dataset.uBan, '', () => renderUsers(body, root))));
      box.querySelectorAll('[data-u-unban]').forEach((b) => b.addEventListener('click', async () => {
        try { await AL.api(`/api/v1/admin/users/${b.dataset.uUnban}/unban`, { method: 'POST' }); AL.toast('已解封'); load(); } catch (e) { AL.toast(e.message, 'err'); }
      }));
      box.querySelectorAll('[data-u-kick]').forEach((b) => b.addEventListener('click', async () => {
        try { await AL.api(`/api/v1/admin/users/${b.dataset.uKick}/kick`, { method: 'POST' }); AL.toast('已吊销该用户全部会话并断开设备连接'); } catch (e) { AL.toast(e.message, 'err'); }
      }));
      const prev = box.querySelector('#users-prev'); if (prev) prev.addEventListener('click', () => { usersState.page = Math.max(1, usersState.page - 1); load(); });
      const next = box.querySelector('#users-next'); if (next) next.addEventListener('click', () => { usersState.page += 1; load(); });
    };
    const doSearch = () => {
      usersState.q = body.querySelector('#user-q').value.trim();
      usersState.status = body.querySelector('#user-status').value;
      usersState.user_type_id = body.querySelector('#user-type-filter').value;
      usersState.page = 1;
      load();
    };
    body.querySelector('#user-search-btn').addEventListener('click', doSearch);
    body.querySelector('#user-q').addEventListener('keydown', (e) => { if (e.key === 'Enter') doSearch(); });
    await load();
  }

  const regState = { status: 'pending', q: '', page: 1, per_page: 20 };

  async function renderRegistrations(body, root) {
    body.innerHTML = `
      <div class="card tight mb-16">
        <div class="row gap-8 wrap">
          <input class="input" id="reg-q" placeholder="搜索邮箱 / 昵称…" value="${AL.esc(regState.q)}" style="max-width:220px">
          <select class="select" id="reg-status" style="width:auto">
            <option value="pending" ${regState.status === 'pending' ? 'selected' : ''}>待审批</option>
            <option value="approved" ${regState.status === 'approved' ? 'selected' : ''}>已通过</option>
            <option value="rejected" ${regState.status === 'rejected' ? 'selected' : ''}>已驳回</option>
            <option value="" ${regState.status === '' ? 'selected' : ''}>全部</option>
          </select>
          <button class="btn btn-primary btn-sm" id="reg-search-btn">${AL.icon('search', 14)} 检索</button>
        </div>
      </div>
      <div id="reg-table"><div class="card muted center">加载中…</div></div>`;
    const load = async () => {
      const box = body.querySelector('#reg-table');
      const params = new URLSearchParams({ status: regState.status, q: regState.q, page: String(regState.page), per_page: String(regState.per_page) });
      let data;
      try {
        data = await AL.api('/api/v1/admin/registrations?' + params.toString());
      } catch (e) {
        box.innerHTML = `<div class="alert alert-error">${AL.esc(e.message)}</div>`;
        return;
      }
      const list = data.requests || [];
      const badge = (st) => st === 'pending'
        ? '<span class="badge badge-amber"><span class="dot"></span>待审批</span>'
        : st === 'approved'
          ? '<span class="badge badge-green"><span class="dot"></span>已通过</span>'
          : '<span class="badge badge-gray"><span class="dot"></span>已驳回</span>';
      box.innerHTML = `
        <div class="table-wrap"><table class="table">
          <thead><tr><th>申请人</th><th>申请说明</th><th>状态</th><th>提交时间</th><th style="width:180px">操作</th></tr></thead>
          <tbody>
            ${list.map((r) => `<tr>
              <td><div style="font-weight:500">${AL.esc(r.nickname || '-')}</div><div class="mono muted" style="font-size:11.5px">${AL.esc(r.email)}</div></td>
              <td class="muted" style="font-size:12px;max-width:320px">${AL.esc(r.reason || '-')}${r.review_note ? `<div class="muted" style="font-size:11px;margin-top:3px">备注：${AL.esc(r.review_note)}</div>` : ''}</td>
              <td>${badge(r.status)}${r.reviewed_at ? `<div class="muted" style="font-size:10.5px;margin-top:3px">${AL.esc(r.reviewer || '')} · ${AL.fmtTime(r.reviewed_at)}</div>` : ''}</td>
              <td class="muted" style="font-size:12px">${AL.fmtTime(r.created_at)}</td>
              <td><div class="row gap-6 wrap">
                ${r.status === 'pending' ? `<button class="btn btn-sm btn-primary" data-reg-approve="${r.id}">通过</button><button class="btn btn-sm btn-danger" data-reg-reject="${r.id}">驳回</button>` : '<span class="muted" style="font-size:12px">已处理</span>'}
              </div></td>
            </tr>`).join('') || '<tr><td colspan="5" class="muted center" style="padding:36px">暂无注册申请</td></tr>'}
          </tbody>
        </table></div>
        <div class="pagination"><span>共 ${data.total} 条 · 第 ${data.page} 页</span><button class="btn btn-sm" id="reg-prev" ${regState.page <= 1 ? 'disabled' : ''}>上一页</button><button class="btn btn-sm" id="reg-next" ${regState.page * regState.per_page >= data.total ? 'disabled' : ''}>下一页</button></div>`;
      box.querySelectorAll('[data-reg-approve]').forEach((b) => b.addEventListener('click', async () => {
        const id = b.dataset.regApprove;
        const ov = AL.modal(`<div class="modal-head"><h3>通过注册申请</h3><button class="modal-close" data-close>×</button></div>
          <p class="muted" style="font-size:13px">通过后将为该邮箱创建正式账号，申请人可直接使用申请时设置的密码登录。</p>
          <div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-primary grow" id="reg-approve-ok">确认通过</button></div>`);
        ov.querySelector('#reg-approve-ok').addEventListener('click', async () => {
          try {
            await AL.api(`/api/v1/admin/registrations/${id}/approve`, { method: 'POST', body: {} });
            if (ov._close) ov._close(); else ov.remove();
            AL.toast('已通过该注册申请');
            load();
          } catch (e) { AL.toast(e.message, 'err'); }
        });
      }));
      box.querySelectorAll('[data-reg-reject]').forEach((b) => b.addEventListener('click', () => {
        const id = b.dataset.regReject;
        const ov = AL.modal(`<div class="modal-head"><h3>驳回注册申请</h3><button class="modal-close" data-close>×</button></div>
          <div class="field"><label>驳回说明（可选，仅管理员可见）</label><input class="input" id="reg-reject-note" maxlength="200" placeholder="如：用途不明确 / 信息不完整"></div>
          <div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-danger grow" id="reg-reject-ok">确认驳回</button></div>`);
        ov.querySelector('#reg-reject-ok').addEventListener('click', async () => {
          try {
            await AL.api(`/api/v1/admin/registrations/${id}/reject`, { method: 'POST', body: { note: ov.querySelector('#reg-reject-note').value.trim() } });
            if (ov._close) ov._close(); else ov.remove();
            AL.toast('已驳回该注册申请');
            load();
          } catch (e) { AL.toast(e.message, 'err'); }
        });
      }));
      const prev = box.querySelector('#reg-prev');
      if (prev) prev.addEventListener('click', () => { regState.page = Math.max(1, regState.page - 1); load(); });
      const next = box.querySelector('#reg-next');
      if (next) next.addEventListener('click', () => { regState.page += 1; load(); });
    };
    const doSearch = () => {
      regState.q = body.querySelector('#reg-q').value.trim();
      regState.status = body.querySelector('#reg-status').value;
      regState.page = 1;
      load();
    };
    body.querySelector('#reg-search-btn').addEventListener('click', doSearch);
    body.querySelector('#reg-q').addEventListener('keydown', (e) => { if (e.key === 'Enter') doSearch(); });
    body.querySelector('#reg-status').addEventListener('change', doSearch);
    await load();
  }

  function openBanModal(userId, nickname, onDone) {
    const ov = AL.modal(
      `<div class="modal-head"><h3>封禁用户 ${AL.esc(nickname || '')}</h3><button class="modal-close" data-close>×</button></div>
      <div class="alert alert-warn" style="font-size:12.5px">封禁后该用户全部 Web 会话立即失效，名下所有在线设备连接与 Web Terminal 会话被主动断开；官网登录与 CLI/API 调用均返回 <span class="mono">403 ACCOUNT_BANNED</span> 并提示管理员联系邮箱（可在站点配置中修改）。</div>
      <div class="field"><label>封禁原因（可选，会展示给被封禁用户）</label><textarea class="input" id="ban-reason" rows="2" placeholder="例如：违反使用规范" style="min-height:60px;font-family:var(--font-sans)"></textarea></div>
      <div class="field"><label>封禁期限（留空为永久）</label><input class="input" id="ban-until" type="datetime-local"></div>
      <div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-danger grow" id="ban-ok">确认封禁</button></div>`
    );
    ov.querySelector('#ban-ok').addEventListener('click', async () => {
      const reason = ov.querySelector('#ban-reason').value.trim();
      const untilRaw = ov.querySelector('#ban-until').value;
      let banned_until = null;
      if (untilRaw) {
        const dt = new Date(untilRaw);
        if (isNaN(dt.getTime()) || dt.getTime() <= Date.now()) { AL.toast('封禁截止时间需晚于当前时间', 'err'); return; }
        banned_until = dt.toISOString();
      }
      try {
        await AL.api(`/api/v1/admin/users/${userId}/ban`, { method: 'POST', body: { reason, banned_until } });
        ov.remove(); AL.toast('用户已封禁，会话与设备连接已断开');
        if (onDone) onDone();
      } catch (e) { AL.toast(e.message, 'err'); }
    });
  }

  async function openUserDetail(userId, onChanged) {
    let d;
    try { d = await AL.api(`/api/v1/admin/users/${userId}`); } catch (e) { AL.toast(e.message, 'err'); return; }
    const u = d.user;
    const me = AL.state.me;
    const isSuper = me.role === 'superadmin';
    const ov = AL.modal(
      `<div class="modal-head"><h3>用户详情 · ${AL.esc(u.nickname)}</h3><button class="modal-close" data-close>×</button></div>
      <div class="row gap-8 wrap mb-12">
        ${u.status === 'banned' ? '<span class="badge badge-red">已封禁</span>' : '<span class="badge badge-green">正常</span>'}
        <span class="badge badge-gray">${AL.esc(u.user_type?.name || '-')}</span>
        <span class="badge ${u.role === 'user' ? 'badge-gray' : 'badge-cyan'}">${u.role === 'superadmin' ? '超级管理员' : u.role === 'admin' ? '管理员' : '普通用户'}</span>
        ${u.hide_on_leaderboard ? '<span class="badge badge-indigo">排行榜匿名</span>' : ''}
      </div>
      ${u.status === 'banned' ? `<div class="alert alert-error" style="font-size:12.5px">封禁原因：${AL.esc(u.ban_reason || '未填写')} · 期限：${u.banned_until ? AL.fmtTime(u.banned_until) : '永久'}</div>` : ''}
      <dl class="kv mb-16" style="grid-template-columns:90px 1fr;font-size:12.5px">
        <dt>用户 ID</dt><dd class="mono">${AL.esc(u.id)}</dd>
        <dt>主邮箱</dt><dd class="mono">${AL.esc(u.email)}</dd>
        <dt>简介</dt><dd>${AL.esc(u.bio || '-')}</dd>
        <dt>注册时间</dt><dd>${AL.fmtTime(u.created_at)}</dd>
        <dt>绑定邮箱</dt><dd>${(d.emails || []).map((e) => `<span class="mono">${AL.esc(e.email)}</span>${e.is_primary ? ' <span class="badge badge-cyan" style="font-size:10px">主</span>' : ''}`).join('、') || '-'}</dd>
        <dt>第三方账号</dt><dd>${(d.oauth || []).map((o) => `${AL.esc(o.provider)} @${AL.esc(o.provider_username || '-')}`).join('、') || '-'}</dd>
      </dl>
      <div class="section-title">调整策略</div>
      <div class="row gap-8 wrap mb-16">
        <select class="select" id="ud-type" style="width:auto">${usersState.types.map((t) => `<option value="${t.id}" ${t.id === u.user_type_id ? 'selected' : ''}>${AL.esc(t.name)} (${t.code})</option>`).join('')}</select>
        <button class="btn btn-sm" id="ud-type-save">保存类型</button>
        ${isSuper ? `<select class="select" id="ud-role" style="width:auto"><option value="user" ${u.role === 'user' ? 'selected' : ''}>普通用户</option><option value="admin" ${u.role === 'admin' ? 'selected' : ''}>管理员</option><option value="superadmin" ${u.role === 'superadmin' ? 'selected' : ''}>超级管理员</option></select><button class="btn btn-sm" id="ud-role-save">保存角色</button>` : ''}
      </div>
      <div class="row gap-8 wrap mb-16">
        ${u.status === 'banned' ? `<button class="btn btn-sm" id="ud-unban">解封账号</button>` : `<button class="btn btn-sm btn-danger" id="ud-ban">封禁账号</button>`}
        <button class="btn btn-sm" id="ud-kick">强制踢下线</button>
      </div>
      <div class="section-title">Key 与设备（${(d.keys || []).length}）</div>
      <div class="table-wrap mb-16"><table class="table"><thead><tr><th>备注 / Key</th><th>设备</th><th>状态</th><th>ACL</th><th></th></tr></thead><tbody>
        ${(d.keys || []).map((k) => `<tr><td>${AL.esc(k.remark || '-')}<div class="mono muted" style="font-size:11px">${AL.esc(k.key_display)}</div></td><td>${AL.esc(k.hostname || '-')}<div class="muted" style="font-size:11px">${k.device_type || ''}</div></td><td><span class="badge ${k.status === 'bound' ? 'badge-green' : 'badge-amber'}">${k.status === 'bound' ? (!k.is_online ? '离线' : '在线') : '未绑定'}</span></td><td class="mono" style="font-size:11.5px">${AL.esc(k.acl_mode)}</td><td>${k.status === 'bound' ? `<button class="btn btn-sm btn-danger" data-ud-unbind="${k.id}">强制解绑</button>` : ''}</td></tr>`).join('') || '<tr><td colspan="5" class="muted center">无 Key</td></tr>'}
      </tbody></table></div>
      <div class="section-title">中继节点（${(d.relays || []).length}）</div>
      <div class="table-wrap mb-16"><table class="table"><thead><tr><th>节点</th><th>地区</th><th>状态</th><th>拥挤度</th><th>累计转发</th><th></th></tr></thead><tbody>
        ${(d.relays || []).map((r) => `<tr><td>${AL.esc(r.node_name)}${r.is_official ? ' <span class="badge badge-indigo" style="font-size:10px">官方</span>' : ''}</td><td>${AL.esc(r.region_city)}, ${AL.esc(r.region_country)}</td><td>${AL.esc(r.status)}</td><td class="mono">${r.congestion_level}%</td><td class="mono">${AL.fmtBytes(r.total_bytes_forwarded)}</td><td>${r.status !== 'disabled' ? `<button class="btn btn-sm btn-danger" data-ud-relay-disable="${r.id}">停用</button>` : ''}</td></tr>`).join('') || '<tr><td colspan="6" class="muted center">无中继节点</td></tr>'}
      </tbody></table></div>
      <div class="section-title">近期安全事件</div>
      <div style="max-height:180px;overflow-y:auto">${(d.events || []).map((e) => `<div class="row gap-8" style="font-size:11.5px;padding:5px 0;border-bottom:1px solid var(--border)"><span class="mono muted">${AL.fmtTime(e.created_at)}</span><span class="badge badge-gray mono" style="font-size:10px">${AL.esc(e.action)}</span><span class="muted grow" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap">${AL.esc(JSON.stringify(e.detail))}</span></div>`).join('') || '<span class="muted">暂无事件</span>'}</div>`,
      { xwide: true, cls: 'detail-drawer' }
    );
    const reloadAll = async () => { ov.remove(); if (onChanged) onChanged(); };
    ov.querySelector('#ud-type-save').addEventListener('click', async () => {
      try { await AL.api(`/api/v1/admin/users/${userId}/type`, { method: 'PUT', body: { user_type_id: Number(ov.querySelector('#ud-type').value) } }); AL.toast('用户类型已更新'); } catch (e) { AL.toast(e.message, 'err'); }
    });
    const roleBtn = ov.querySelector('#ud-role-save');
    if (roleBtn) roleBtn.addEventListener('click', async () => {
      try { await AL.api(`/api/v1/admin/users/${userId}/role`, { method: 'PUT', body: { role: ov.querySelector('#ud-role').value } }); AL.toast('角色已更新'); ov.remove(); if (onChanged) onChanged(); } catch (e) { AL.toast(e.message, 'err'); }
    });
    const banBtn = ov.querySelector('#ud-ban');
    if (banBtn) banBtn.addEventListener('click', () => { ov.remove(); openBanModal(userId, u.nickname, onChanged); });
    const unbanBtn = ov.querySelector('#ud-unban');
    if (unbanBtn) unbanBtn.addEventListener('click', async () => {
      try { await AL.api(`/api/v1/admin/users/${userId}/unban`, { method: 'POST' }); ov.remove(); AL.toast('已解封'); if (onChanged) onChanged(); } catch (e) { AL.toast(e.message, 'err'); }
    });
    ov.querySelector('#ud-kick').addEventListener('click', async () => {
      try { await AL.api(`/api/v1/admin/users/${userId}/kick`, { method: 'POST' }); AL.toast('已强制踢下线并断开设备'); } catch (e) { AL.toast(e.message, 'err'); }
    });
    ov.querySelectorAll('[data-ud-unbind]').forEach((b) => b.addEventListener('click', () => {
      AL.modal(`<div class="modal-head"><h3>强制解绑异常 Key</h3><button class="modal-close" data-close>×</button></div><div class="alert alert-warn">解绑后原设备立即下线，Key 恢复为未绑定状态，可重新绑定新设备。确认操作？</div><div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-danger grow" id="force-unbind-ok">确认解绑</button></div>`, { onMount: (m) => m.querySelector('#force-unbind-ok').addEventListener('click', async () => { try { await AL.api(`/api/v1/admin/keys/${b.dataset.udUnbind}/unbind`, { method: 'POST' }); m.remove(); AL.toast('Key 已强制解绑'); ov.remove(); if (onChanged) onChanged(); } catch (e) { AL.toast(e.message, 'err'); } }) });
    }));
    ov.querySelectorAll('[data-ud-relay-disable]').forEach((b) => b.addEventListener('click', async () => {
      try { await AL.api(`/api/v1/admin/relays/${b.dataset.udRelayDisable}/disable`, { method: 'POST' }); AL.toast('中继节点已停用'); ov.remove(); if (onChanged) onChanged(); } catch (e) { AL.toast(e.message, 'err'); }
    }));
  }

  // ---------------------------------------------------------------------------
  // Announcements admin
  // ---------------------------------------------------------------------------
  async function renderAnnouncements(body, root) {
    const data = await AL.api('/api/v1/admin/announcements');
    const list = data.announcements || [];
    const catMap = { system: '系统公告', release: '版本更新', maintenance: '维护通知', relay: '中继动态', security: '安全提醒' };
    body.innerHTML = `
      <div class="row between mb-16"><span class="muted" style="font-size:12.5px">共 ${list.length} 条公告 · 正文入库与渲染双重 XSS 清洗</span><button class="btn btn-primary" id="ann-new">${AL.icon('plus', 15)} 新建公告</button></div>
      <div class="table-wrap"><table class="table">
        <thead><tr><th>标题</th><th>类型 / 级别</th><th>展示位置</th><th>范围</th><th>状态</th><th>阅读</th><th>发布时间</th><th style="width:220px">操作</th></tr></thead>
        <tbody>${list.map((a) => `<tr>
          <td><div style="font-weight:500">${a.is_pinned ? AL.icon('zap', 12) + ' ' : ''}${AL.esc(a.title)}</div></td>
          <td><span class="badge badge-gray">${AL.esc(catMap[a.category] || a.category)}</span> ${a.level === 'urgent' ? '<span class="badge badge-red">紧急</span>' : a.level === 'important' ? '<span class="badge badge-amber">重要</span>' : '<span class="badge badge-gray">普通</span>'}</td>
          <td class="muted mono" style="font-size:11px">${(a.placements || []).join(', ')}</td>
          <td class="muted" style="font-size:11.5px">${a.target_scope === 'all' ? '全站' : a.target_scope === 'authenticated' ? '仅登录用户' : '指定用户类型'}</td>
          <td><span class="badge ${a.status === 'published' ? 'badge-green' : a.status === 'draft' ? 'badge-amber' : 'badge-gray'}">${a.status === 'published' ? '已发布' : a.status === 'draft' ? '草稿' : '已撤回'}</span></td>
          <td class="mono">${a.read_count}</td>
          <td class="muted" style="font-size:11.5px">${AL.fmtTime(a.publish_at || a.created_at)}</td>
          <td><div class="row gap-6 wrap">
            <button class="btn btn-sm" data-ann-edit="${a.id}">编辑</button>
            ${a.status === 'published' ? `<button class="btn btn-sm" data-ann-status="revoked" data-ann-id="${a.id}">撤回</button>` : `<button class="btn btn-sm btn-primary" data-ann-status="published" data-ann-id="${a.id}">发布</button>`}
            <button class="btn btn-sm btn-danger" data-ann-del="${a.id}">删除</button>
          </div></td>
        </tr>`).join('') || '<tr><td colspan="8" class="muted center" style="padding:36px">暂无公告，点击右上角新建</td></tr>'}</tbody>
      </table></div>`;
    const reload = () => renderAnnouncements(body, root);
    body.querySelector('#ann-new').addEventListener('click', () => openAnnouncementModal(null, reload));
    const byId = {};
    list.forEach((a) => { byId[a.id] = a; });
    body.querySelectorAll('[data-ann-edit]').forEach((b) => b.addEventListener('click', () => openAnnouncementModal(byId[b.dataset.annEdit], reload)));
    body.querySelectorAll('[data-ann-status]').forEach((b) => b.addEventListener('click', async () => {
      try { await AL.api(`/api/v1/admin/announcements/${b.dataset.annId}/status`, { method: 'POST', body: { status: b.dataset.annStatus } }); AL.toast('状态已更新'); reload(); } catch (e) { AL.toast(e.message, 'err'); }
    }));
    body.querySelectorAll('[data-ann-del]').forEach((b) => b.addEventListener('click', () => {
      AL.modal(`<div class="modal-head"><h3>删除公告</h3><button class="modal-close" data-close>×</button></div><div class="alert alert-warn">删除后不可恢复，确认删除该公告？</div><div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-danger grow" id="ann-del-ok">确认删除</button></div>`, { onMount: (m) => m.querySelector('#ann-del-ok').addEventListener('click', async () => { try { await AL.api(`/api/v1/admin/announcements/${b.dataset.annDel}`, { method: 'DELETE' }); m.remove(); AL.toast('公告已删除'); reload(); } catch (e) { AL.toast(e.message, 'err'); } }) });
    }));
  }

  function toLocalInput(iso) {
    if (!iso) return '';
    const d = new Date(iso);
    if (isNaN(d.getTime())) return '';
    const pad = (x) => String(x).padStart(2, '0');
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }
  function fromLocalInput(v) {
    if (!v) return null;
    const d = new Date(v);
    return isNaN(d.getTime()) ? null : d.toISOString();
  }

  function openAnnouncementModal(a, onDone) {
    const isEdit = !!a;
    const arr = (a && a.placements) || ['banner', 'console'];
    const ov = AL.modal(
      `<div class="modal-head"><h3>${isEdit ? '编辑公告' : '新建公告'}</h3><button class="modal-close" data-close>×</button></div>
      <div class="field"><label>标题（最多 120 字）</label><input class="input" id="an-title" value="${AL.esc((a && a.title) || '')}" maxlength="120"></div>
      <div class="form-grid-2">
        <div class="field"><label>公告类型</label><select class="select" id="an-cat">${[['system', '系统公告'], ['release', '版本更新'], ['maintenance', '维护通知'], ['relay', '中继动态'], ['security', '安全提醒']].map(([v, l]) => `<option value="${v}" ${(a && a.category) === v ? 'selected' : ''}>${l}</option>`).join('')}</select></div>
        <div class="field"><label>重要级别</label><select class="select" id="an-level">${[['info', '普通'], ['important', '重要'], ['urgent', '紧急']].map(([v, l]) => `<option value="${v}" ${(a && a.level) === v ? 'selected' : ''}>${l}</option>`).join('')}</select></div>
      </div>
      <div class="field"><label>正文（Markdown，服务端会执行 HTML 白名单清洗防 XSS）</label><textarea class="textarea" id="an-content" rows="7">${AL.esc((a && a.content_md) || '')}</textarea></div>
      <div class="field"><label>展示位置（可多选）</label><div class="row gap-12 wrap">${[['banner', '官网顶部横幅'], ['console', '控制台通知中心'], ['modal', '登录后弹窗（重要/紧急）'], ['cli', 'CLI 心跳摘要']].map(([v, l]) => `<label class="switch"><input type="checkbox" class="an-place" value="${v}" ${arr.includes(v) ? 'checked' : ''}><span class="track"></span><span>${l}</span></label>`).join('')}</div></div>
      <div class="form-grid-2">
        <div class="field"><label>定向范围</label><select class="select" id="an-scope"><option value="all" ${(a && a.target_scope) === 'all' ? 'selected' : ''}>全站可见</option><option value="authenticated" ${(a && a.target_scope) === 'authenticated' ? 'selected' : ''}>仅登录用户</option><option value="user_type" ${(a && a.target_scope) === 'user_type' ? 'selected' : ''}>指定用户类型可见</option></select></div>
        <div class="field"><label>开始展示时间（留空立即）</label><input class="input" id="an-publish" type="datetime-local" value="${toLocalInput(a && a.publish_at)}"></div>
        <div class="field"><label>自动过期下线时间（可空）</label><input class="input" id="an-expire" type="datetime-local" value="${toLocalInput(a && a.expire_at)}"></div>
        <div class="field"><label>发布状态</label><select class="select" id="an-status"><option value="published" ${(a && a.status) === 'published' ? 'selected' : !a ? 'selected' : ''}>立即发布</option><option value="draft" ${(a && a.status) === 'draft' ? 'selected' : ''}>保存草稿</option></select></div>
      </div>
      <label class="switch mb-16"><input type="checkbox" id="an-pinned" ${a && a.is_pinned ? 'checked' : ''}><span class="track"></span><span>置顶显示</span></label>
      <div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-primary grow" id="an-save">${isEdit ? '保存修改' : '保存公告'}</button></div>`
    );
    ov.querySelector('#an-save').addEventListener('click', async () => {
      const placements = Array.from(ov.querySelectorAll('.an-place:checked')).map((x) => x.value);
      const bodyObj = {
        title: ov.querySelector('#an-title').value.trim(),
        content_md: ov.querySelector('#an-content').value,
        category: ov.querySelector('#an-cat').value,
        level: ov.querySelector('#an-level').value,
        placements,
        target_scope: ov.querySelector('#an-scope').value,
        is_pinned: ov.querySelector('#an-pinned').checked,
        publish_at: fromLocalInput(ov.querySelector('#an-publish').value),
        expire_at: fromLocalInput(ov.querySelector('#an-expire').value),
        status: ov.querySelector('#an-status').value,
      };
      try {
        if (isEdit) await AL.api(`/api/v1/admin/announcements/${a.id}`, { method: 'PUT', body: bodyObj });
        else await AL.api('/api/v1/admin/announcements', { method: 'POST', body: bodyObj });
        ov.remove(); AL.toast(isEdit ? '公告已更新' : '公告已创建'); onDone();
      } catch (e) { AL.toast(e.message, 'err'); }
    });
  }

  // ---------------------------------------------------------------------------
  // Settings
  // ---------------------------------------------------------------------------
  async function renderSettings(body, root) {
    const data = await AL.api('/api/v1/admin/settings');
    const s = data.settings || {};
    const me = AL.state.me;
    const isSuper = me.role === 'superadmin';
    const val = (k) => (s[k] && s[k].value) || {};
    const g = (k, f, d) => { const v = val(k); return v[f] == null ? d : v[f]; };
    const gh = val('oauth_github'), ld = val('oauth_linuxdo');
    const dlValue = val('download_links');
    let mirrors = Array.isArray(dlValue.mirrors)
      ? dlValue.mirrors.map((m) => ({ label: m.label || '', url: m.url || '', note: m.note || '' }))
      : [];
    const mirrorRowsHtml = () => mirrors.map((m, i) => `<div class="mirror-edit-row mb-8">
      <div class="form-grid-3">
        <div class="field"><label>线路名称</label><input class="input" data-mirror-field="label" data-mirror-index="${i}" value="${AL.esc(m.label || '')}" placeholder="如：百度网盘"></div>
        <div class="field"><label>下载链接</label><input class="input mono" data-mirror-field="url" data-mirror-index="${i}" value="${AL.esc(m.url || '')}" placeholder="https://..."></div>
        <div class="field"><label>备注（可选）</label><input class="input" data-mirror-field="note" data-mirror-index="${i}" value="${AL.esc(m.note || '')}" placeholder="提取码 / 版本说明"></div>
      </div>
      <button class="btn btn-sm btn-danger mt-8" data-mirror-del="${i}">${AL.icon('trash', 13)} 删除线路</button>
    </div>`).join('');
    const DL_KEYS = [
      'version', 'windows_installer_x64', 'windows_installer_arm64',
      'windows_x64', 'windows_arm64', 'macos_arm64', 'macos_intel',
      'linux_x64', 'linux_arm64',
    ];
    const DL_LABELS = {
      version: '版本号（如 v1.0.2）',
      windows_installer_x64: 'Windows 可视化安装器 · x64',
      windows_installer_arm64: 'Windows 可视化安装器 · arm64',
      windows_x64: 'Windows 便携版 EXE · x64（自更新使用）',
      windows_arm64: 'Windows 便携版 EXE · arm64',
      macos_arm64: 'macOS Apple Silicon',
      macos_intel: 'macOS Intel',
      linux_x64: 'Linux x86_64',
      linux_arm64: 'Linux aarch64',
    };
    const dlField = (k, hint) => `<div class="field"><label>${DL_LABELS[k]}</label><input class="input mono" id="dl-${k}" value="${AL.esc(dlValue[k] || '')}" placeholder="${AL.esc(hint)}"></div>`;
    const oauthForm = (key, label, v) => `<div class="card mb-16">
      <div class="row between mb-12"><div class="section-title" style="margin:0">${label} 第三方登录参数</div><label class="switch"><input type="checkbox" id="${key}-enabled" ${v.enabled ? 'checked' : ''} ${isSuper ? '' : 'disabled'}><span class="track"></span><span>启用</span></label></div>
      ${isSuper ? '' : '<div class="alert alert-warn" style="font-size:12px">仅超级管理员可修改 OAuth 密钥与回调参数</div>'}
      <div class="form-grid-2">
        <div class="field"><label>Client ID</label><input class="input mono" id="${key}-client-id" value="${AL.esc(v.client_id || '')}" ${isSuper ? '' : 'disabled'}></div>
        <div class="field"><label>Client Secret ${v.has_secret ? '<span class="badge badge-green" style="font-size:10px">已配置</span>' : ''}</label><input class="input mono" id="${key}-client-secret" value="${AL.esc(v.client_secret || '')}" placeholder="输入新的 Client Secret（不回传明文）" ${isSuper ? '' : 'disabled'}></div>
        <div class="field"><label>回调地址（redirect_uri）</label><input class="input mono" id="${key}-redirect-uri" value="${AL.esc(v.redirect_uri || '')}" placeholder="${location.origin}/api/v1/auth/oauth/${key === 'oauth-github' ? 'github' : 'linuxdo'}/callback" ${isSuper ? '' : 'disabled'}><div class="hint copyable" data-copy="${location.origin}/api/v1/auth/oauth/${key === 'oauth-github' ? 'github' : 'linuxdo'}/callback" data-copy-msg="回调地址已复制">默认回调：${location.origin}/api/v1/auth/oauth/${key === 'oauth-github' ? 'github' : 'linuxdo'}/callback（点击复制）</div></div>
        <div class="field"><label>Scope 权限范围</label><input class="input mono" id="${key}-scope" value="${AL.esc(v.scope || '')}" ${isSuper ? '' : 'disabled'}></div>
        <div class="field"><label>Authorize URL</label><input class="input mono" id="${key}-authorize-url" value="${AL.esc(v.authorize_url || '')}" ${isSuper ? '' : 'disabled'}></div>
        <div class="field"><label>Token URL</label><input class="input mono" id="${key}-token-url" value="${AL.esc(v.token_url || '')}" ${isSuper ? '' : 'disabled'}></div>
        <div class="field" style="grid-column:span 2"><label>UserInfo URL</label><input class="input mono" id="${key}-userinfo-url" value="${AL.esc(v.userinfo_url || '')}" ${isSuper ? '' : 'disabled'}></div>
      </div>
      ${isSuper ? `<button class="btn btn-primary btn-sm" data-save-oauth="${key}">保存 ${label} 配置</button>` : ''}
    </div>`;

    body.innerHTML = `
      <div class="card mb-16">
        <div class="section-title">全站基础信息与品牌（保存后通过配置版本热生效）</div>
        <div class="form-grid-2">
          <div class="field"><label>站点名称</label><input class="input" id="set-site-name" value="${AL.esc(g('site_name', 'value', 'AgentLink'))}"></div>
          <div class="field"><label>管理员联系邮箱（封禁解封提示 / API 错误响应 / 页脚实时读取）</label><input class="input mono" id="set-admin-email" value="${AL.esc(g('admin_contact_email', 'value', ''))}"></div>
          <div class="field" style="grid-column:span 2"><label>站点标语</label><input class="input" id="set-tagline" value="${AL.esc(g('site_tagline', 'value', ''))}"></div>
          <div class="field"><label>SEO 标题</label><input class="input" id="set-seo-title" value="${AL.esc(g('seo_title', 'value', ''))}"></div>
          <div class="field"><label>SEO 关键词</label><input class="input" id="set-seo-keywords" value="${AL.esc(g('seo_keywords', 'value', ''))}"></div>
          <div class="field" style="grid-column:span 2"><label>SEO 描述</label><textarea class="input" id="set-seo-desc" rows="2" style="min-height:56px;font-family:var(--font-sans)">${AL.esc(g('seo_description', 'value', ''))}</textarea></div>
          <div class="field"><label>Logo URL（可选）</label><input class="input mono" id="set-logo" value="${AL.esc(g('brand_logo_url', 'value', ''))}"></div>
          <div class="field"><label>Favicon URL（可选）</label><input class="input mono" id="set-favicon" value="${AL.esc(g('favicon_url', 'value', ''))}"></div>
        </div>
        <div class="row gap-24 wrap mb-16">
          <label class="switch"><input type="checkbox" id="set-register-enabled" ${g('register_enabled', 'value', true) ? 'checked' : ''}><span class="track"></span><span>开放注册申请</span></label>
          <label class="switch"><input type="checkbox" id="set-captcha-enabled" ${g('captcha_enabled', 'value', true) ? 'checked' : ''}><span class="track"></span><span>启用滑块人机验证</span></label>
        </div>
        <div class="form-grid-2 mb-16"><div class="field"><label>每日注册人数上限</label><input class="input" id="set-register-daily-limit" type="number" min="0" max="1000000" step="1" inputmode="numeric" value="${AL.esc(g('register_daily_limit', 'value', 0))}" aria-describedby="register-limit-hint"><div class="hint" id="register-limit-hint">按自然日（UTC）统计审批通过的账号数量。设为 0 表示不限制。</div></div></div>
        <div class="field"><label>知名邮箱域名白名单（每行或用逗号分隔）</label><textarea class="textarea" id="set-email-whitelist" rows="4">${AL.esc((g('email_whitelist', 'value', []) || []).join('\n'))}</textarea></div>
        <div class="cms-nested mt-16">
          <div class="cms-nested-title">下载配置（可视化）</div>
          <div class="muted mb-12" style="font-size:12px">所有下载地址按平台在此维护，保存后立即生效。留空的平台在官网显示「链接待配置」，留空的网盘线路不会展示。</div>
          <div class="form-grid-2">
            ${dlField('version', 'v1.0.2')}
            ${dlField('windows_installer_x64', 'https://.../AgentLink-Setup-1.0.2-x64.exe')}
            ${dlField('windows_installer_arm64', '可与 x64 安装器相同')}
            ${dlField('windows_x64', 'https://.../agentlink-x86_64-pc-windows-msvc.exe')}
            ${dlField('windows_arm64', 'https://...')}
            ${dlField('macos_arm64', 'https://...')}
            ${dlField('macos_intel', 'https://...')}
            ${dlField('linux_x64', 'https://.../agentlink-x86_64-unknown-linux-gnu')}
            ${dlField('linux_arm64', 'https://.../agentlink-aarch64-unknown-linux-gnu')}
          </div>
          <div class="field mt-12"><label>网盘 / 备用下载线路</label><div class="cms-repeat" id="mirror-rows">${mirrorRowsHtml()}</div><button class="btn btn-sm mt-8" id="mirror-add">${AL.icon('plus', 13)} 添加线路</button></div>
        </div>
        <button class="btn btn-primary" id="save-global-settings">${AL.icon('check', 15)} 保存全站配置</button>
      </div>
      ${oauthForm('oauth-github', 'GitHub', gh)}
      ${oauthForm('oauth-linuxdo', 'LinuxDo', ld)}
      <p class="muted" style="font-size:12px">当前管理员联系邮箱：<span class="mono">${AL.esc(data.admin_contact_email || '')}</span> · 配置版本会写入 <span class="mono">config_version</span> 缓存热加载</p>`;
    const syncMirrorFields = () => {
      body.querySelectorAll('[data-mirror-field]').forEach((el) => {
        const m = mirrors[Number(el.dataset.mirrorIndex)];
        if (m) m[el.dataset.mirrorField] = el.value;
      });
    };
    const refreshMirrors = () => {
      body.querySelector('#mirror-rows').innerHTML = mirrorRowsHtml();
      body.querySelectorAll('[data-mirror-del]').forEach((b) => b.addEventListener('click', () => {
        syncMirrorFields();
        mirrors.splice(Number(b.dataset.mirrorDel), 1);
        refreshMirrors();
      }));
    };
    refreshMirrors();
    body.querySelector('#mirror-add').addEventListener('click', () => {
      syncMirrorFields();
      mirrors.push({ label: '', url: '', note: '' });
      refreshMirrors();
    });
    body.querySelectorAll('[data-copy]').forEach((b) => b.addEventListener('click', () => AL.copy(b.dataset.copy, b.dataset.copyMsg)));
    body.querySelector('#save-global-settings').addEventListener('click', async () => {
      const dl = Object.assign({}, dlValue);
      syncMirrorFields();
      for (const k of DL_KEYS) dl[k] = body.querySelector(`#dl-${k}`).value.trim();
      const badUrl = DL_KEYS.find((k) => k !== 'version' && dl[k] && !/^https?:\/\//i.test(dl[k]));
      if (badUrl) { AL.toast(`${DL_LABELS[badUrl]} 必须以 http:// 或 https:// 开头`, 'err'); return; }
      if (mirrors.some((m) => m.url && m.url.trim() && !/^https?:\/\//i.test(m.url.trim()))) {
        AL.toast('网盘链接必须以 http:// 或 https:// 开头', 'err'); return;
      }
      dl.mirrors = mirrors
        .filter((m) => m.url && m.url.trim())
        .map((m) => ({ label: (m.label || '').trim(), url: m.url.trim(), note: (m.note || '').trim() }));
      const wl = body.querySelector('#set-email-whitelist').value.split(/[\n,，\s]+/).map((x) => x.trim()).filter(Boolean);
      const payload = {
        site_name: body.querySelector('#set-site-name').value.trim(),
        site_tagline: body.querySelector('#set-tagline').value.trim(),
        admin_contact_email: body.querySelector('#set-admin-email').value.trim(),
        seo_title: body.querySelector('#set-seo-title').value.trim(),
        seo_description: body.querySelector('#set-seo-desc').value.trim(),
        seo_keywords: body.querySelector('#set-seo-keywords').value.trim(),
        brand_logo_url: body.querySelector('#set-logo').value.trim(),
        favicon_url: body.querySelector('#set-favicon').value.trim(),
        register_enabled: body.querySelector('#set-register-enabled').checked,
        captcha_enabled: body.querySelector('#set-captcha-enabled').checked,
        register_daily_limit: Number(body.querySelector('#set-register-daily-limit').value || 0),
        email_whitelist: wl,
        download_links: dl,
      };
      try {
        await AL.api('/api/v1/admin/settings', { method: 'PUT', body: payload });
        AL.toast('全站配置已保存并热生效');
        await AL.loadSite(true);
        AL.rerender();
      } catch (e) { AL.toast(e.message, 'err'); }
    });
    body.querySelectorAll('[data-save-oauth]').forEach((b) => b.addEventListener('click', async () => {
      const k = b.dataset.saveOauth;
      const payload = {
        [k === 'oauth-github' ? 'oauth_github' : 'oauth_linuxdo']: {
          enabled: body.querySelector(`#${k}-enabled`).checked,
          client_id: body.querySelector(`#${k}-client-id`).value.trim(),
          client_secret: body.querySelector(`#${k}-client-secret`).value.trim(),
          redirect_uri: body.querySelector(`#${k}-redirect-uri`).value.trim(),
          scope: body.querySelector(`#${k}-scope`).value.trim(),
          authorize_url: body.querySelector(`#${k}-authorize-url`).value.trim(),
          token_url: body.querySelector(`#${k}-token-url`).value.trim(),
          userinfo_url: body.querySelector(`#${k}-userinfo-url`).value.trim(),
        },
      };
      try {
        await AL.api('/api/v1/admin/settings', { method: 'PUT', body: payload });
        AL.toast('OAuth 配置已保存并热加载');
        await AL.renderAdmin(root, 'settings');
      } catch (e) { AL.toast(e.message, 'err'); }
    }));
  }

  // ---------------------------------------------------------------------------
  // Page CMS
  // ---------------------------------------------------------------------------
  const CMS_SECTION_LABELS = {
    'home.hero': '首页 · 首屏', 'home.bento': '首页 · 核心能力', 'home.routing': '首页 · 智能路由',
    'home.pricing': '首页 · 定价', 'home.faq': '首页 · 常见问题', 'home.footer': '首页 · 页脚',
    'download.download': '下载页', 'relay.intro': '中继页 · 介绍与规则',
    'auth.login': '登录页', 'auth.register': '注册页',
    'legal.terms': '用户协议', 'legal.privacy': '隐私政策', 'legal.rules': '使用规范',
  };
  const CMS_FIELD_LABELS = {
    badge: '徽标文案', title: '标题', subtitle: '副标题', description: '描述', primary_cta: '主按钮文案',
    secondary_cta: '次按钮文案', stats: '统计指标', items: '卡片列表', steps: '步骤列表', rules: '规则列表',
    links: '链接列表', commands: '命令示例', features: '权益列表', icon: '图标', accent: '强调色',
    desc: '描述', key: '标识', latency: '延迟参考', color: '颜色', price: '价格', price_note: '价格说明',
    cta: '按钮文案', q: '问题', a: '回答', label: '名称', href: '链接地址', cmd: '命令',
    sha256_note: '校验说明', updated: '更新日期', body_md: '正文（Markdown）',
    password_hint: '密码规则提示', banned_template: '封禁提示模板', copyright: '版权信息',
  };
  const CMS_ICONS = ['rust', 'terminal', 'lock', 'log', 'monitor', 'globe'];
  const CMS_ACCENTS = ['cyan', 'indigo', 'emerald', 'amber', 'sky', 'rose'];
  const CMS_FIELDS = {
    icon: { type: 'select', options: CMS_ICONS },
    accent: { type: 'select', options: CMS_ACCENTS },
    color: { type: 'color' },
    body_md: { type: 'markdown' },
    desc: { type: 'textarea' }, a: { type: 'textarea' }, sha256_note: { type: 'textarea' },
    password_hint: { type: 'textarea' }, banned_template: { type: 'textarea' },
    subtitle: { type: 'textarea' }, description: { type: 'textarea' },
  };

  function cmsClone(v) { return JSON.parse(JSON.stringify(v)); }
  function cmsGetPath(obj, path) {
    return String(path).split('.').reduce((o, k) => (o == null ? o : o[/^\d+$/.test(k) ? Number(k) : k]), obj);
  }
  function cmsSetPath(obj, path, value) {
    const parts = String(path).split('.');
    let cur = obj;
    for (let i = 0; i < parts.length - 1; i++) {
      const k = /^\d+$/.test(parts[i]) ? Number(parts[i]) : parts[i];
      if (cur[k] == null || typeof cur[k] !== 'object') cur[k] = /^\d+$/.test(parts[i + 1]) ? [] : {};
      cur = cur[k];
    }
    const last = parts[parts.length - 1];
    cur[/^\d+$/.test(last) ? Number(last) : last] = value;
  }
  function cmsDeletePath(obj, path) {
    const parts = String(path).split('.');
    const last = parts.pop();
    const arr = cmsGetPath(obj, parts.join('.'));
    if (Array.isArray(arr) && /^\d+$/.test(last)) arr.splice(Number(last), 1);
  }
  function cmsInferType(key, value) {
    if (typeof value === 'boolean') return 'boolean';
    if (typeof value === 'number') return 'number';
    if (Array.isArray(value)) return value.length && value[0] && typeof value[0] === 'object' ? 'objectList' : 'list';
    if (value && typeof value === 'object') return 'object';
    if (typeof value === 'string' && value.length > 100) return 'textarea';
    return 'text';
  }
  function cmsField(label, control, hint) {
    return `<div class="field"><label>${AL.esc(label)}</label>${control}${hint ? `<div class="hint">${hint}</div>` : ''}</div>`;
  }
  function cmsFieldHtml(key, value, path, def) {
    def = Object.assign({}, CMS_FIELDS[key] || {}, def || {});
    const type = def.type || cmsInferType(key, value);
    const label = def.label || CMS_FIELD_LABELS[key] || key;
    const attr = `data-cms-path="${AL.esc(path)}"`;
    if (type === 'boolean') {
      return `<label class="switch cms-switch"><input type="checkbox" ${attr} data-cms-type="boolean" ${value ? 'checked' : ''}><span class="track"></span><span>${AL.esc(label)}</span></label>`;
    }
    if (type === 'select') {
      const opts = (def.options || []).map((o) => `<option value="${AL.esc(o)}" ${o === value ? 'selected' : ''}>${AL.esc(o)}</option>`).join('');
      return cmsField(label, `<select class="select" ${attr} data-cms-type="string">${opts}</select>`);
    }
    if (type === 'color') {
      const hex = /^#[0-9a-f]{6}$/i.test(String(value || '')) ? value : '#E1261C';
      return cmsField(label, `<div class="row gap-8 cms-color-pair"><input type="color" ${attr} data-cms-type="string" value="${hex}" style="width:42px;padding:2px;height:34px"><input class="input mono" ${attr} data-cms-type="string" data-cms-color="1" value="${AL.esc(value || hex)}"></div>`);
    }
    if (type === 'number') {
      return cmsField(label, `<input class="input mono" type="number" ${attr} data-cms-type="number" value="${AL.esc(value == null ? 0 : value)}">`);
    }
    if (type === 'textarea' || type === 'markdown') {
      const rows = type === 'markdown' ? 10 : 4;
      return cmsField(label, `<textarea class="textarea" rows="${rows}" ${attr} data-cms-type="string">${AL.esc(value == null ? '' : value)}</textarea>`);
    }
    if (type === 'list') {
      const rows = (value || []).map((v, i) => `<div class="row gap-8 mb-8"><span class="mono muted" style="width:26px">${i + 1}</span><input class="input grow" data-cms-path="${AL.esc(`${path}.${i}`)}" data-cms-type="string" value="${AL.esc(v)}"><button class="btn btn-sm btn-danger" data-cms-del="${AL.esc(`${path}.${i}`)}" title="删除">${AL.icon('trash', 13)}</button></div>`).join('');
      return cmsField(label, `<div class="cms-repeat">${rows}<button class="btn btn-sm" data-cms-add="${AL.esc(path)}" data-cms-kind="string">${AL.icon('plus', 13)} 添加一项</button></div>`);
    }
    if (type === 'objectList') {
      const sample = (value || [])[0] || (def.item || { title: '', desc: '' });
      const keys = def.fields ? Object.keys(def.fields) : Object.keys(sample);
      const items = (value || []).map((item, i) => {
        const fields = keys.map((k) => cmsFieldHtml(k, (item || {})[k], `${path}.${i}.${k}`, def.fields && def.fields[k])).join('');
        return `<div class="cms-repeat-item"><div class="row between mb-8"><span class="mono muted">#${i + 1}</span><button class="btn btn-sm btn-danger" data-cms-del="${AL.esc(`${path}.${i}`)}" title="删除此条">${AL.icon('trash', 13)}</button></div><div class="cms-field-grid">${fields}</div></div>`;
      }).join('');
      return cmsField(label, `<div class="cms-repeat">${items}<button class="btn btn-sm" data-cms-add="${AL.esc(path)}" data-cms-kind="object">${AL.icon('plus', 13)} 添加一条</button></div>`);
    }
    if (type === 'object') {
      const keys = def.fields ? Object.keys(def.fields) : Object.keys(value || {});
      const fields = keys.map((k) => cmsFieldHtml(k, (value || {})[k], `${path}.${k}`, def.fields && def.fields[k])).join('');
      return `<div class="cms-nested"><div class="cms-nested-title">${AL.esc(label)}</div><div class="cms-field-grid">${fields}</div></div>`;
    }
    return cmsField(label, `<input class="input" ${attr} data-cms-type="string" value="${AL.esc(value == null ? '' : value)}">`);
  }
  function cmsPreviewRow(item) {
    if (!item || typeof item !== 'object') return '';
    const head = item.title || item.label || item.q || item.key || '';
    const body = item.desc || item.a || item.cmd || item.href || item.latency || '';
    return `<div class="cms-preview-row"><b>${AL.esc(String(head))}</b>${body ? `<span>${AL.esc(String(body))}</span>` : ''}</div>`;
  }
  function cmsPreviewHtml(sectionValue) {
    const v = sectionValue;
    if (!v || typeof v !== 'object') return `<pre class="mono" style="white-space:pre-wrap">${AL.esc(JSON.stringify(v, null, 2))}</pre>`;
    const out = [];
    if (v.badge) out.push(`<div class="cms-preview-badge">${AL.esc(v.badge)}</div>`);
    if (v.title) out.push(`<h3 class="cms-preview-title">${AL.esc(v.title)}</h3>`);
    if (v.subtitle || v.description || v.price_note) out.push(`<p class="cms-preview-sub">${AL.esc(v.subtitle || v.description || v.price_note)}</p>`);
    if (v.price) out.push(`<div class="cms-preview-price">${AL.esc(v.price)}</div>`);
    if (Array.isArray(v.stats) && v.stats.length) out.push(`<div class="cms-preview-stats">${v.stats.map((s) => `<span>${AL.esc(s)}</span>`).join('')}</div>`);
    ['items', 'steps', 'rules', 'links', 'commands'].forEach((k) => {
      if (Array.isArray(v[k]) && v[k].length) out.push(`<div class="cms-preview-label">${AL.esc(CMS_FIELD_LABELS[k] || k)}</div>${v[k].map(cmsPreviewRow).join('')}`);
    });
    if (Array.isArray(v.features) && v.features.length) out.push(`<div class="cms-preview-label">权益列表</div>${v.features.map((s) => `<div class="cms-preview-row"><span>${AL.esc(s)}</span></div>`).join('')}`);
    if (v.body_md) out.push(`<div class="cms-preview-label">正文预览</div><p class="cms-preview-sub">${AL.esc(String(v.body_md).slice(0, 600))}${String(v.body_md).length > 600 ? '…' : ''}</p>`);
    return out.join('') || '<div class="muted" style="font-size:12px">此区块暂无可预览内容</div>';
  }

  async function renderPages(body, root) {
    let data = await AL.api('/api/v1/admin/pages');
    const pages = data.pages || {};
    let slug = 'home';
    let mode = 'visual';
    let activeSection = '';
    let working = {};

    const render = (keepWorking) => {
      const p = pages[slug];
      const sections = (p && p.sections) || {};
      if (!keepWorking) working = cmsClone(sections);
      const keys = Object.keys(sections);
      if (!keys.includes(activeSection)) activeSection = keys[0] || '';
      const previewLink = { home: '#/', download: '#/download', relay: '#/relay', about: '#/about', legal: '#/legal/terms', auth: '#/login' }[slug] || '#/';
      body.innerHTML = `
        <div class="card tight mb-16">
          <div class="row gap-12 wrap">
            <span class="section-title" style="margin:0">选择页面</span>
            <select class="select" id="cms-slug" style="width:auto">${Object.keys(pages).map((s) => `<option value="${s}" ${s === slug ? 'selected' : ''}>${s}</option>`).join('')}</select>
            <span class="muted" style="font-size:12px">更新于 ${p ? AL.fmtTime(p.updated_at) : '-'} · 保存后立即生效</span>
            <div class="seg" id="cms-mode"><button data-mode="visual" class="${mode === 'visual' ? 'active' : ''}">可视化</button><button data-mode="json" class="${mode === 'json' ? 'active' : ''}">高级 JSON</button></div>
            <div style="margin-left:auto" class="row gap-8">
              <button class="btn btn-sm" id="cms-reload">${AL.icon('refresh', 13)} 重新加载</button>
              <button class="btn btn-sm btn-primary" id="cms-save">${AL.icon('check', 13)} 保存</button>
            </div>
          </div>
        </div>
        <div id="cms-visual" ${mode === 'visual' ? '' : 'hidden'}>
          <div class="cms-visual">
            <aside class="cms-sections"><div class="cms-pane-title">页面区块</div><div class="cms-section-list">${keys.map((k) => `<button class="cms-section-btn ${k === activeSection ? 'active' : ''}" data-cms-section="${AL.esc(k)}"><span class="mono">${AL.esc(k)}</span><small>${AL.esc(CMS_SECTION_LABELS[`${slug}.${k}`] || '自定义区块')}</small></button>`).join('') || '<span class="muted" style="font-size:12px">暂无区块</span>'}</div></aside>
            <div class="cms-editor" id="cms-editor"></div>
            <aside class="cms-preview"><div class="cms-pane-title">结构预览 · <span id="cms-preview-key">${AL.esc(activeSection)}</span></div><div id="cms-preview-body"></div><div class="cms-preview-foot"><a class="btn btn-sm btn-block" href="${previewLink}" target="_blank">打开线上页面 ${AL.icon('globe', 13)}</a></div></aside>
          </div>
        </div>
        <div class="card" id="cms-json-view" ${mode === 'json' ? '' : 'hidden'}>
          <div class="row between mb-8"><div class="section-title" style="margin:0">高级 JSON 编辑</div><button class="btn btn-sm" id="cms-format">格式化</button></div>
          <div class="muted mb-12" style="font-size:12px">可直接编辑完整区块 JSON；切换回「可视化」或保存时会校验格式。富文本在入库与渲染时均做消毒。</div>
          <textarea class="textarea" id="cms-json" rows="26" spellcheck="false">${AL.esc(JSON.stringify(working, null, 2))}</textarea>
        </div>
        `;

      const editor = body.querySelector('#cms-editor');
      const previewBody = body.querySelector('#cms-preview-body');
      const renderEditor = () => {
        const val = working[activeSection];
        const keys = val && typeof val === 'object' ? Object.keys(val) : [];
        editor.innerHTML = `
          <div class="row between mb-12"><div><div class="section-title" style="margin:0">${AL.esc(CMS_SECTION_LABELS[`${slug}.${activeSection}`] || activeSection)}</div><div class="muted mono" style="font-size:11.5px">${AL.esc(activeSection)} · ${keys.length} 个字段</div></div><span class="badge badge-gray">${AL.esc(activeSection)}</span></div>
          <div class="cms-field-grid">${keys.map((k) => cmsFieldHtml(k, val[k], `${activeSection}.${k}`)).join('') || '<span class="muted" style="font-size:12.5px">该区块为空对象</span>'}</div>`;
        previewBody.innerHTML = cmsPreviewHtml(val);
        body.querySelector('#cms-preview-key').textContent = activeSection;
      };
      const onEdit = (e) => {
        const el = e.target.closest('[data-cms-path]');
        if (!el) return;
        let value = el.dataset.cmsType === 'boolean' ? el.checked : el.dataset.cmsType === 'number' ? Number(el.value || 0) : el.value;
        if (el.matches('input[type=color]')) {
          const text = el.parentElement.querySelector('[data-cms-color]');
          if (text) text.value = value;
        } else if (el.hasAttribute('data-cms-color') && /^#[0-9a-f]{6}$/i.test(el.value)) {
          const picker = el.parentElement.querySelector('input[type=color]');
          if (picker) picker.value = el.value;
        }
        cmsSetPath(working, el.dataset.cmsPath, value);
        previewBody.innerHTML = cmsPreviewHtml(working[activeSection]);
      };
      editor.addEventListener('input', onEdit);
      editor.addEventListener('change', onEdit);
      editor.addEventListener('click', (e) => {
        const add = e.target.closest('[data-cms-add]');
        if (add) {
          const path = add.dataset.cmsAdd;
          const arr = cmsGetPath(working, path);
          if (!Array.isArray(arr)) return;
          arr.push(add.dataset.cmsKind === 'object' ? cmsClone(arr[0] || { title: '', desc: '' }) : '');
          renderEditor();
          return;
        }
        const del = e.target.closest('[data-cms-del]');
        if (del) { cmsDeletePath(working, del.dataset.cmsDel); renderEditor(); }
      });

      body.querySelectorAll('[data-cms-section]').forEach((b) => b.addEventListener('click', () => {
        activeSection = b.dataset.cmsSection;
        body.querySelectorAll('[data-cms-section]').forEach((x) => x.classList.toggle('active', x === b));
        renderEditor();
      }));
      const collect = () => {
        if (mode === 'json') {
          try {
            const obj = JSON.parse(body.querySelector('#cms-json').value);
            if (!obj || typeof obj !== 'object' || Array.isArray(obj)) throw new Error('必须为 JSON 对象');
            working = obj;
          } catch (err) { AL.toast('JSON 解析失败：' + err.message, 'err'); return null; }
        }
        return working;
      };
      body.querySelectorAll('#cms-mode button').forEach((b) => b.addEventListener('click', () => {
        const next = b.dataset.mode;
        if (next === mode) return;
        if (next === 'visual') {
          try {
            const obj = JSON.parse(body.querySelector('#cms-json').value);
            if (!obj || typeof obj !== 'object' || Array.isArray(obj)) throw new Error('必须为 JSON 对象');
            working = obj;
            activeSection = Object.keys(working)[0] || '';
          } catch (err) { AL.toast('JSON 解析失败：' + err.message, 'err'); return; }
        } else {
          body.querySelector('#cms-json').value = JSON.stringify(working, null, 2);
        }
        mode = next;
        render(true);
      }));
      body.querySelector('#cms-format').addEventListener('click', () => {
        try { body.querySelector('#cms-json').value = JSON.stringify(JSON.parse(body.querySelector('#cms-json').value), null, 2); } catch (err) { AL.toast('JSON 格式无效: ' + err.message, 'err'); }
      });
      body.querySelector('#cms-slug').addEventListener('change', (e) => { slug = e.target.value; activeSection = ''; render(); });
      body.querySelector('#cms-reload').addEventListener('click', async () => {
        data = await AL.api('/api/v1/admin/pages'); Object.assign(pages, data.pages); render();
      });
      body.querySelector('#cms-save').addEventListener('click', async () => {
        const sec = collect(); if (!sec) return;
        try {
          await AL.api(`/api/v1/admin/pages/${slug}`, { method: 'PUT', body: { sections: sec } });
          AL.state.pageCache = {};
          AL.toast('已保存并生效，页面缓存已刷新');
          data = await AL.api('/api/v1/admin/pages'); Object.assign(pages, data.pages); render();
        } catch (err) { AL.toast(err.message, 'err'); }
      });
      renderEditor();
    };
    render();
  }

  // ---------------------------------------------------------------------------
  // User types
  // ---------------------------------------------------------------------------
  async function renderTypes(body, root) {
    const data = await AL.api('/api/v1/admin/user-types');
    const list = data.user_types || [];
    const isSuper = AL.state.me.role === 'superadmin';
    body.innerHTML = `
      <div class="row between mb-16 wrap gap-8"><span class="muted" style="font-size:12.5px">默认全员 <b>不限制设备数量</b>；管理员全部使用无限制策略。${isSuper ? '' : '（仅超级管理员可新增/修改/删除）'}</span>${isSuper ? `<button class="btn btn-primary" id="type-new">${AL.icon('plus', 15)} 新增用户类型</button>` : ''}</div>
      <div class="table-wrap"><table class="table">
        <thead><tr><th>名称</th><th>标识</th><th>API 速率上限</th><th>单次 Shell 超时</th><th>允许中继贡献</th><th>管理员无限制</th><th>用户数</th><th style="width:150px">操作</th></tr></thead>
        <tbody>${list.map((t) => `<tr>
          <td style="font-weight:500">${AL.esc(t.name)}</td><td class="mono">${AL.esc(t.code)}</td>
          <td class="mono">${t.api_rpm > 0 ? t.api_rpm + ' 次/分' : '无限制'}</td>
          <td class="mono">${t.max_exec_timeout_sec} 秒</td>
          <td>${t.allow_relay ? '<span class="badge badge-green">允许</span>' : '<span class="badge badge-gray">禁止</span>'}</td>
          <td>${t.is_admin_unlimited ? '<span class="badge badge-indigo">是</span>' : '<span class="badge badge-gray">否</span>'}</td>
          <td class="mono">${t.user_count}</td>
          <td>${isSuper ? `<div class="row gap-6"><button class="btn btn-sm" data-type-edit="${t.id}">编辑</button>${['free', 'admin'].includes(t.code) ? '' : `<button class="btn btn-sm btn-danger" data-type-del="${t.id}">删除</button>`}</div>` : '<span class="muted" style="font-size:11.5px">只读</span>'}</td>
        </tr>`).join('')}</tbody>
      </table></div>
      <p class="muted mt-12" style="font-size:12px">限制说明：API 速率 = 每个用户每分钟 Agent API 请求上限（0 表示不限）；单次 Shell 超时 = 单次 agent/exec 最长执行秒数；管理员角色不受以上限制。设备数量对所有类型均无上限。</p>`;
    const reload = () => renderTypes(body, root);
    body.querySelector('#type-new')?.addEventListener('click', () => openTypeModal(null, reload));
    const byId = {}; list.forEach((t) => { byId[t.id] = t; });
    body.querySelectorAll('[data-type-edit]').forEach((b) => b.addEventListener('click', () => openTypeModal(byId[b.dataset.typeEdit], reload)));
    body.querySelectorAll('[data-type-del]').forEach((b) => b.addEventListener('click', () => {
      AL.modal(`<div class="modal-head"><h3>删除用户类型</h3><button class="modal-close" data-close>×</button></div><div class="alert alert-warn">仅当没有任何用户使用该类型时才可删除。确认删除？</div><div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-danger grow" id="type-del-ok">确认删除</button></div>`, { onMount: (m) => m.querySelector('#type-del-ok').addEventListener('click', async () => { try { await AL.api(`/api/v1/admin/user-types/${b.dataset.typeDel}`, { method: 'DELETE' }); m.remove(); AL.toast('已删除'); reload(); } catch (e) { AL.toast(e.message, 'err'); } }) });
    }));
  }

  function openTypeModal(t, onDone) {
    const isEdit = !!t;
    const ov = AL.modal(
      `<div class="modal-head"><h3>${isEdit ? '编辑用户类型' : '新增用户类型'}</h3><button class="modal-close" data-close>×</button></div>
      <div class="form-grid-2">
        <div class="field"><label>类型标识（字母/数字/下划线）</label><input class="input mono" id="tm-code" value="${AL.esc((t && t.code) || '')}" ${isEdit ? 'disabled' : ''} placeholder="例如 scholar"></div>
        <div class="field"><label>显示名称</label><input class="input" id="tm-name" value="${AL.esc((t && t.name) || '')}" placeholder="例如 团队内测"></div>
        <div class="field"><label>API 速率上限（次/分钟，0 = 不限）</label><input class="input mono" id="tm-rpm" type="number" min="0" value="${t ? t.api_rpm : 120}"></div>
        <div class="field"><label>单次 Shell 超时（秒）</label><input class="input mono" id="tm-timeout" type="number" min="1" value="${t ? t.max_exec_timeout_sec : 300}"></div>
      </div>
      <div class="row gap-24 mb-16 wrap">
        <label class="switch"><input type="checkbox" id="tm-relay" ${!t || t.allow_relay ? 'checked' : ''}><span class="track"></span><span>允许开启中继贡献</span></label>
        <label class="switch"><input type="checkbox" id="tm-unlimited" ${t && t.is_admin_unlimited ? 'checked' : ''}><span class="track"></span><span>管理员无限制策略</span></label>
      </div>
      <div class="alert alert-info" style="font-size:12px">所有用户类型均不限制添加设备数量。</div>
      <div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-primary grow" id="tm-save">保存</button></div>`
    );
    ov.querySelector('#tm-save').addEventListener('click', async () => {
      const payload = {
        code: ov.querySelector('#tm-code').value.trim(),
        name: ov.querySelector('#tm-name').value.trim(),
        api_rpm: Number(ov.querySelector('#tm-rpm').value || 0),
        max_exec_timeout_sec: Number(ov.querySelector('#tm-timeout').value || 300),
        allow_relay: ov.querySelector('#tm-relay').checked,
        is_admin_unlimited: ov.querySelector('#tm-unlimited').checked,
      };
      try {
        if (isEdit) await AL.api(`/api/v1/admin/user-types/${t.id}`, { method: 'PUT', body: payload });
        else await AL.api('/api/v1/admin/user-types', { method: 'POST', body: payload });
        ov.remove(); AL.toast('用户类型已保存'); onDone();
      } catch (e) { AL.toast(e.message, 'err'); }
    });
  }

  // ---------------------------------------------------------------------------
  // Relays admin
  // ---------------------------------------------------------------------------
  async function renderRelays(body) {
    const data = await AL.api('/api/v1/admin/relays');
    const list = data.relays || [];
    body.innerHTML = `
      <div class="row between mb-16 wrap gap-8"><span class="muted" style="font-size:12.5px">共 ${list.length} 个中继节点（官方 ${list.filter((r) => r.is_official).length} · 社区 ${list.filter((r) => !r.is_official).length}）</span><button class="btn btn-sm" id="relays-refresh">${AL.icon('refresh', 13)} 刷新</button></div>
      <div class="table-wrap"><table class="table">
        <thead><tr><th>节点名称</th><th>类型 / 归属</th><th>地区</th><th>带宽上限 / 实时</th><th>拥挤度</th><th>累计转发</th><th>状态</th><th style="width:190px">操作</th></tr></thead>
        <tbody>${list.map((r) => `<tr>
          <td><div style="font-weight:500">${AL.esc(r.node_name)}</div><div class="mono muted" style="font-size:10.5px">${AL.esc(r.id)}</div></td>
          <td>${r.is_official ? '<span class="badge badge-indigo">官方</span>' : '<span class="badge badge-cyan">社区</span>'}<div class="muted" style="font-size:11px;margin-top:2px">${AL.esc(r.owner_nickname || r.owner_email || '平台')}</div></td>
          <td>${AL.esc(r.region_city)}, ${AL.esc(r.region_country)}</td>
          <td class="mono" style="font-size:12px">${Number(r.bandwidth_limit_mbps || 0).toFixed(0)} / ${Number(r.measured_mbps || 0).toFixed(1)} Mbps</td>
          <td><span class="badge ${r.congestion_level >= 80 ? 'badge-red' : r.congestion_level >= 45 ? 'badge-amber' : 'badge-green'}">${r.congestion_level}%</span></td>
          <td class="mono" style="font-size:12px">${AL.fmtBytes(r.total_bytes_forwarded)}</td>
          <td><span class="badge ${r.status === 'online' ? 'badge-green' : r.status === 'disabled' ? 'badge-red' : 'badge-gray'}">${r.status === 'online' ? '在线' : r.status === 'disabled' ? '已停用' : '离线'}</span></td>
          <td><div class="row gap-6">
            ${r.status !== 'disabled' ? `<button class="btn btn-sm btn-danger" data-relay-disable="${r.id}">停用</button>` : `<button class="btn btn-sm" data-relay-enable="${r.id}">启用</button>`}
            <button class="btn btn-sm btn-danger" data-relay-del="${r.id}">删除</button>
          </div></td>
        </tr>`).join('') || '<tr><td colspan="8" class="muted center" style="padding:36px">暂无中继节点</td></tr>'}</tbody>
      </table></div>`;
    const reload = () => renderRelays(body);
    body.querySelector('#relays-refresh').addEventListener('click', reload);
    body.querySelectorAll('[data-relay-disable]').forEach((b) => b.addEventListener('click', async () => { try { await AL.api(`/api/v1/admin/relays/${b.dataset.relayDisable}/disable`, { method: 'POST' }); AL.toast('节点已停用'); reload(); } catch (e) { AL.toast(e.message, 'err'); } }));
    body.querySelectorAll('[data-relay-enable]').forEach((b) => b.addEventListener('click', async () => { try { await AL.api(`/api/v1/admin/relays/${b.dataset.relayEnable}/enable`, { method: 'POST' }); AL.toast('节点已启用'); reload(); } catch (e) { AL.toast(e.message, 'err'); } }));
    body.querySelectorAll('[data-relay-del]').forEach((b) => b.addEventListener('click', () => {
      AL.modal(`<div class="modal-head"><h3>删除中继节点</h3><button class="modal-close" data-close>×</button></div><div class="alert alert-warn">删除节点将同时删除其历史流量与贡献值记录，操作不可恢复。确认删除？</div><div class="row gap-8"><button class="btn grow" data-close>取消</button><button class="btn btn-danger grow" id="relay-del-ok">确认删除</button></div>`, { onMount: (m) => m.querySelector('#relay-del-ok').addEventListener('click', async () => { try { await AL.api(`/api/v1/admin/relays/${b.dataset.relayDel}`, { method: 'DELETE' }); m.remove(); AL.toast('节点已删除'); reload(); } catch (e) { AL.toast(e.message, 'err'); } }) });
    }));
  }

  // ---------------------------------------------------------------------------
  // Audit
  // ---------------------------------------------------------------------------
  async function renderAudit(body) {
    body.innerHTML = `
      <div class="card tight mb-16"><div class="row gap-8 wrap"><input class="input" id="audit-filter" placeholder="按 action 过滤，如 admin. / key. / acl." style="max-width:300px"><button class="btn btn-primary btn-sm" id="audit-go">${AL.icon('search', 14)} 查询</button></div></div>
      <div id="audit-table"><div class="card muted center">加载中…</div></div>`;
    const load = async () => {
      const box = body.querySelector('#audit-table');
      const filter = body.querySelector('#audit-filter').value.trim();
      const data = await AL.api('/api/v1/admin/audit?limit=150&action=' + encodeURIComponent(filter));
      box.innerHTML = `<div class="table-wrap"><table class="table">
        <thead><tr><th style="width:150px">时间</th><th>操作者</th><th>Action</th><th>目标</th><th>IP</th><th>详情</th></tr></thead>
        <tbody>${(data.logs || []).map((l) => `<tr>
          <td class="mono muted" style="font-size:11.5px;white-space:nowrap">${AL.fmtTime(l.created_at)}</td>
          <td style="font-size:12px">${AL.esc(l.actor_nickname || l.actor_email || '系统 / 匿名')}<div class="muted mono" style="font-size:10.5px">${AL.esc(l.actor_user_id || '')}</div></td>
          <td><span class="badge badge-gray mono" style="font-size:11px">${AL.esc(l.action)}</span></td>
          <td class="mono muted" style="font-size:11px">${AL.esc((l.target_type || '') + (l.target_id ? ':' + l.target_id : ''))}</td>
          <td class="mono muted" style="font-size:11px">${AL.esc(l.ip || '-')}</td>
          <td><button class="btn btn-sm" data-audit-detail="${AL.esc(l.id)}">查看详情</button></td>
        </tr>`).join('') || '<tr><td colspan="6" class="muted center" style="padding:36px">暂无审计记录</td></tr>'}</tbody>
      </table></div><div class="pagination"><span>显示 ${(data.logs || []).length} / 共 ${data.total} 条</span></div>`;
      box.querySelectorAll('[data-audit-detail]').forEach((b) => b.addEventListener('click', () => {
        const log = (data.logs || []).find((item) => String(item.id) === b.dataset.auditDetail);
        if (!log) return;
        const detail = log.detail && typeof log.detail === 'object' ? log.detail : {};
        const rows = Object.keys(detail).map((key) => `<div class="detail-field"><span>${AL.esc(key)}</span><code>${AL.esc(typeof detail[key] === 'object' ? JSON.stringify(detail[key], null, 2) : String(detail[key]))}</code></div>`).join('');
        AL.modal(`<div class="modal-head"><div><h3>日志详情</h3><div class="muted">${AL.esc(log.action)} · ${AL.fmtTime(log.created_at)}</div></div><button class="modal-close" data-close>×</button></div><div class="detail-fields">${rows || '<div class="empty-state">此条日志没有附加字段</div>'}</div>`, { cls: 'detail-drawer' });
      }));
    };
    body.querySelector('#audit-go').addEventListener('click', load);
    body.querySelector('#audit-filter').addEventListener('keydown', (e) => { if (e.key === 'Enter') load(); });
    await load();
  }
})();
