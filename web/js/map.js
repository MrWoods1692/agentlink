(function () {
  const AL = (window.AL = window.AL || {});

  function project(lat, lng) {
    const x = ((lng + 180) / 360) * 960 + 20;
    const y = ((82 - lat) / 140) * 440 + 20;
    return [Math.max(0, Math.min(1000, x)), Math.max(0, Math.min(480, y))];
  }
  function poly(points) {
    return points
      .map((p, i) => {
        const [x, y] = project(p[1], p[0]);
        return (i ? 'L' : 'M') + x.toFixed(1) + ' ' + y.toFixed(1);
      })
      .join(' ') + ' Z';
  }
  const CONTINENTS = [
    [[-168, 64], [-140, 70], [-100, 72], [-62, 68], [-52, 49], [-72, 42], [-80, 26], [-97, 18], [-112, 30], [-125, 42], [-138, 58]],
    [[-80, 12], [-60, 10], [-35, -5], [-40, -22], [-58, -38], [-68, -54], [-74, -40], [-72, -18], [-82, 0]],
    [[-10, 36], [0, 44], [10, 55], [25, 70], [45, 68], [40, 50], [30, 45], [20, 38], [0, 36]],
    [[-17, 35], [10, 37], [32, 31], [43, 12], [51, 10], [42, -12], [35, -28], [20, -35], [12, -25], [8, -5], [-8, 5], [-17, 15]],
    [[40, 68], [70, 75], [110, 75], [160, 68], [178, 60], [160, 50], [140, 45], [135, 35], [122, 22], [105, 10], [95, 15], [80, 8], [72, 20], [60, 25], [48, 30], [45, 45], [55, 55], [45, 62]],
    [[114, -22], [130, -12], [146, -18], [153, -30], [146, -39], [132, -34], [116, -35]],
    [[-55, 60], [-44, 62], [-38, 72], [-52, 76], [-60, 68]],
    [[130, 31], [142, 34], [146, 44], [140, 46], [133, 38]],
    [[-10, 50], [-4, 50], [-4, 58], [-8, 58]],
    [[96, 6], [106, -2], [118, -8], [130, -4], [120, 4], [104, 8]],
  ];
  const REGION_GROUPS = {
    china: ['China'],
    asia: ['Japan', 'Singapore', 'South Korea', 'India', 'Australia', 'United Arab Emirates'],
    europe: ['Germany', 'United Kingdom', 'France', 'Netherlands'],
    americas: ['United States', 'Canada', 'Brazil'],
    other: ['South Africa'],
  };
  const CONGESTION_COLOR = { free: '#10B981', mid: '#F59E0B', high: '#EF4444' };
  function congKey(c) {
    return c >= 80 ? 'high' : c >= 45 ? 'mid' : 'free';
  }
  AL.congColor = function (c) {
    return CONGESTION_COLOR[congKey(c)];
  };
  AL.congLabel = function (c) {
    return c >= 80 ? '拥挤' : c >= 45 ? '适中' : '空闲';
  };

  AL.fetchRelayMap = async function (force) {
    const cached = AL._relayMap;
    if (!force && cached && Date.now() - cached.at < 15000) return cached.data;
    const data = await AL.api('/api/v1/public/relay-map');
    AL._relayMap = { at: Date.now(), data };
    return data;
  };

  AL.renderRelayMap = async function (container, opts) {
    opts = opts || {};
    container.innerHTML = `<div class="card" style="min-height:320px;display:flex;align-items:center;justify-content:center;color:var(--muted)">正在加载全球中继节点…</div>`;
    let data;
    try {
      data = await AL.fetchRelayMap();
    } catch (e) {
      container.innerHTML = `<div class="card empty-state"><p>中继网络数据加载失败：${AL.esc(e.message)}</p></div>`;
      return null;
    }
    const state = { type: 'all', region: 'all', selected: null, listLimit: opts.compact ? 6 : 200 };
    const wrap = document.createElement('div');
    wrap.className = 'relay-layout';
    container.innerHTML = '';
    container.appendChild(wrap);

    let nodeIndexById = {};
    function filtered() {
      return data.nodes.filter((n) => {
        if (state.type === 'official' && !n.is_official) return false;
        if (state.type === 'community' && n.is_official) return false;
        if (state.type === 'free' && !(n.status === 'online' && n.congestion_level < 45)) return false;
        if (state.region !== 'all') {
          const allowed = REGION_GROUPS[state.region] || [];
          if (!allowed.includes(n.region_country)) return false;
        }
        return true;
      });
    }

    function render() {
      const nodes = filtered();
      const s = data.summary;
      const clusters = new Map();
      nodes.forEach((n) => {
        const key = n.region_city + '|' + n.geo_lat.toFixed(1) + '|' + n.geo_lng.toFixed(1);
        if (!clusters.has(key)) clusters.set(key, []);
        clusters.get(key).push(n);
      });
      let svg = `<svg viewBox="0 0 1000 480" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="全球中继节点分布地图">
        <defs>
          <radialGradient id="mapGlow" cx="50%" cy="45%" r="60%"><stop offset="0%" stop-color="#22D3EE" stop-opacity=".10"/><stop offset="100%" stop-color="#0B0D12" stop-opacity="0"/></radialGradient>
        </defs>
        <rect x="0" y="0" width="1000" height="480" fill="url(#mapGlow)"/>`;
      for (let x = 0; x <= 1000; x += 1000 / 12) svg += `<line class="map-grid-line" x1="${x}" y1="0" x2="${x}" y2="480"/>`;
      for (let y = 0; y <= 480; y += 60) svg += `<line class="map-grid-line" x1="0" y1="${y}" x2="1000" y2="${y}"/>`;
      CONTINENTS.forEach((pts) => { svg += `<path class="map-continent" d="${poly(pts)}"/>`; });
      // lat/lng guide labels
      svg += `<text x="24" y="466" fill="currentColor" opacity=".35" font-size="10" font-family="monospace">-180°</text><text x="936" y="466" fill="currentColor" opacity=".35" font-size="10" font-family="monospace">180°</text>`;
      let nodeIndex = 0;
      clusters.forEach((group, key) => {
        const n0 = group[0];
        const [x, y] = project(n0.geo_lat, n0.geo_lng);
        const online = group.filter((g) => g.status === 'online');
        const worst = online.length ? Math.max(...online.map((g) => g.congestion_level)) : 100;
        if (group.length > 1) {
          const color = online.length ? CONGESTION_COLOR[congKey(worst)] : '#64748B';
          svg += `<g class="map-cluster" data-cluster="${AL.esc(key)}" transform="translate(${x.toFixed(1)},${y.toFixed(1)})" style="cursor:pointer">
            <circle r="22" fill="${color}" opacity=".10"/>
            <circle r="14" fill="var(--panel-2)" stroke="${color}" stroke-width="1.6"/>
            <text text-anchor="middle" dy="3.5" font-size="11" font-weight="700" fill="${color}" font-family="monospace">${group.length}</text>
          </g>`;
        } else {
          const n = group[0];
          const isOfficial = n.is_official;
          const isOnline = n.status === 'online';
          const color = isOfficial ? '#6366F1' : isOnline ? CONGESTION_COLOR[congKey(n.congestion_level)] : '#64748B';
          const idx = nodeIndex++;
          nodeIndexById[n.id] = idx;
          const selected = state.selected === n.id;
          if (isOfficial) {
            svg += `<g class="map-node" data-node="${idx}" transform="translate(${x.toFixed(1)},${y.toFixed(1)})" style="cursor:pointer">
              ${isOnline ? `<circle class="halo" r="9" fill="none" stroke="${color}" stroke-width="1.4" opacity=".6"/>` : ''}
              <rect x="-6.5" y="-6.5" width="13" height="13" rx="2" transform="rotate(45)" fill="${color}" stroke="${selected ? '#fff' : 'rgba(255,255,255,.55)'}" stroke-width="${selected ? 1.8 : 1}"/>
              <circle r="2" fill="#0B0D12"/>
            </g>`;
          } else {
            const r = Math.max(4.5, Math.min(8.5, 4.5 + Math.log10(Math.max(1, n.bandwidth_limit_mbps)) * 1.1));
            svg += `<g class="map-node" data-node="${idx}" transform="translate(${x.toFixed(1)},${y.toFixed(1)})" style="cursor:pointer">
              ${isOnline && n.congestion_level < 45 ? `<circle class="halo" r="${r + 2}" fill="none" stroke="${color}" stroke-width="1.2" opacity=".55"/>` : ''}
              <circle r="${r}" fill="${color}" opacity="${isOnline ? 0.95 : 0.45}" stroke="${selected ? '#fff' : 'rgba(255,255,255,.4)'}" stroke-width="${selected ? 1.8 : 1}"/>
            </g>`;
          }
        }
      });
      svg += '</svg>';

      const listRows = nodes
        .slice()
        .sort((a, b) => (b.status === 'online') - (a.status === 'online') || a.congestion_level - b.congestion_level)
        .slice(0, state.listLimit)
        .map((n) => {
          const c = n.is_official ? '#6366F1' : n.status === 'online' ? CONGESTION_COLOR[congKey(n.congestion_level)] : '#64748B';
          return `<div class="relay-mini ${state.selected === n.id ? 'active' : ''}" data-list-node="${n.id}">
            <span class="rm-dot ${n.is_official ? 'official' : ''}" style="background:${c};box-shadow:0 0 8px ${c}88"></span>
            <span class="rm-name">${AL.esc(n.node_name)}</span>
            <span class="rm-region">${AL.esc(n.region_city)} · ${n.is_official ? '官方' : '社区'} · ${n.status === 'online' ? AL.congLabel(n.congestion_level) : '离线'}</span>
          </div>`;
        })
        .join('');

      wrap.innerHTML = `
        <div class="map-panel">
          <div class="map-toolbar">
            <div class="seg" data-filter="type">
              <button data-type="all" class="${state.type === 'all' ? 'active' : ''}">全部</button>
              <button data-type="official" class="${state.type === 'official' ? 'active' : ''}">官方节点</button>
              <button data-type="community" class="${state.type === 'community' ? 'active' : ''}">社区节点</button>
              <button data-type="free" class="${state.type === 'free' ? 'active' : ''}">仅看空闲</button>
            </div>
            <select class="select" data-filter="region" style="width:auto;padding:5px 30px 5px 10px;font-size:12px">
              <option value="all">全部地区</option>
              <option value="china">中国</option>
              <option value="asia">亚洲 / 大洋洲</option>
              <option value="europe">欧洲</option>
              <option value="americas">美洲</option>
              <option value="other">其他</option>
            </select>
            <span class="muted" style="font-size:11.5px;margin-left:auto">坐标已脱敏至城市级中心点</span>
          </div>
          <div class="map-canvas-wrap">
            ${svg}
            <div class="map-tooltip" id="map-tooltip"></div>
          </div>
          <div class="map-meta">
            <span>节点总数 <b>${s.total}</b></span>
            <span>官方 <b>${s.official}</b></span>
            <span>社区 <b>${s.community}</b></span>
            <span>在线 <b>${s.online}</b></span>
            <span>空闲节点 <b>${s.free}</b></span>
            <span>在线带宽上限 <b>${Number(s.online_bandwidth_mbps || 0).toFixed(0)}</b> Mbps</span>
          </div>
          <div class="legend">
            <span><i style="background:#6366F1" class="dia"></i>官方节点（菱形）</span>
            <span><i style="background:#10B981"></i>社区 · 空闲</span>
            <span><i style="background:#F59E0B"></i>社区 · 适中</span>
            <span><i style="background:#EF4444"></i>社区 · 拥挤</span>
            <span><i style="background:#64748B"></i>离线 / 停用</span>
          </div>
        </div>
        <div class="card tight">
          <div class="row between mb-8"><span class="section-title" style="margin:0">节点清单 · 实时拥挤度</span><span class="muted" style="font-size:11.5px">${nodes.length} 个节点</span></div>
          <div class="relay-list" id="relay-node-list">${listRows || '<div class="empty-state" style="padding:28px"><p>当前筛选条件下没有中继节点</p></div>'}</div>
          ${nodes.length > state.listLimit ? `<button class="btn btn-sm btn-block mt-8" data-more>加载更多节点</button>` : ''}
        </div>`;

      // events
      wrap.querySelectorAll('[data-type]').forEach((b) =>
        b.addEventListener('click', () => {
          state.type = b.dataset.type;
          render();
        })
      );
      const regionSel = wrap.querySelector('[data-filter="region"]');
      regionSel.value = state.region;
      regionSel.addEventListener('change', () => {
        state.region = regionSel.value;
        render();
      });
      const tooltip = wrap.querySelector('#map-tooltip');
      const canvasWrap = wrap.querySelector('.map-canvas-wrap');
      const positionTip = (ev) => {
        const rect = canvasWrap.getBoundingClientRect();
        let left = ev.clientX - rect.left + 14;
        let top = ev.clientY - rect.top + 12;
        const tw = tooltip.offsetWidth || 230;
        const th = tooltip.offsetHeight || 130;
        if (left + tw > rect.width - 8) left = ev.clientX - rect.left - tw - 12;
        if (top + th > rect.height - 8) top = ev.clientY - rect.top - th - 10;
        tooltip.style.left = Math.max(6, left) + 'px';
        tooltip.style.top = Math.max(6, top) + 'px';
      };
      const tipHtml = (n) => {
        const color = n.is_official ? '#6366F1' : n.status === 'online' ? CONGESTION_COLOR[congKey(n.congestion_level)] : '#64748B';
        return `<div class="mt-title"><span style="width:8px;height:8px;border-radius:${n.is_official ? '2px' : '50%'};background:${color};display:inline-block"></span>${AL.esc(n.node_name)}</div>
          <div class="muted" style="font-size:11px">${AL.esc(n.region_city)}, ${AL.esc(n.region_country)} · ${n.is_official ? '官方节点' : '社区节点'} · 贡献者 ${AL.esc(n.owner_display)}</div>
          <div class="mt-row"><span>状态</span><b>${n.status === 'online' ? '在线' : '离线'} · ${AL.congLabel(n.congestion_level)} ${n.congestion_level}%</b></div>
          <div class="mt-row"><span>带宽上限</span><b>${Number(n.bandwidth_limit_mbps || 0).toFixed(0)} Mbps</b></div>
          <div class="mt-row"><span>实时负载</span><b>${Number(n.measured_mbps || 0).toFixed(1)} Mbps</b></div>
          <div class="mt-row"><span>稳定在线</span><b>${AL.fmtDuration(n.stable_online_seconds)}</b></div>
          <div class="mt-row"><span>延迟状态</span><b>${AL.esc(n.latency_status)}</b></div>
          <div class="mt-row"><span>区域稀缺系数</span><b>${Number(n.region_scarcity_factor || 1).toFixed(2)}</b></div>`;
      };
      wrap.querySelectorAll('.map-node').forEach((el) => {
        const idx = Number(el.dataset.node);
        const n = nodes[idx];
        if (!n) return;
        el.addEventListener('mouseenter', (ev) => {
          tooltip.innerHTML = tipHtml(n);
          tooltip.classList.add('show');
          positionTip(ev);
        });
        el.addEventListener('mousemove', positionTip);
        el.addEventListener('mouseleave', () => tooltip.classList.remove('show'));
        el.addEventListener('click', () => {
          state.selected = state.selected === n.id ? null : n.id;
          render();
        });
      });
      wrap.querySelectorAll('.map-cluster').forEach((el) => {
        const key = el.dataset.cluster;
        const group = clusters.get(key) || [];
        el.addEventListener('mouseenter', (ev) => {
          tooltip.innerHTML = `<div class="mt-title">${AL.esc(group[0].region_city)} · ${group.length} 个同城节点</div>` + group.slice(0, 5).map((n) => `<div class="mt-row"><span>${AL.esc(n.node_name)}</span><b style="color:${n.is_official ? '#818CF8' : AL.congColor(n.congestion_level)}">${n.status === 'online' ? AL.congLabel(n.congestion_level) : '离线'}</b></div>`).join('') + (group.length > 5 ? `<div class="muted" style="font-size:11px;margin-top:4px">还有 ${group.length - 5} 个节点…</div>` : '');
          tooltip.classList.add('show');
          positionTip(ev);
        });
        el.addEventListener('mousemove', positionTip);
        el.addEventListener('mouseleave', () => tooltip.classList.remove('show'));
        el.addEventListener('click', () => {
          state.selected = group[0].id;
          render();
        });
      });
      wrap.querySelectorAll('[data-list-node]').forEach((el) => {
        el.addEventListener('click', () => {
          state.selected = state.selected === el.dataset.listNode ? null : el.dataset.listNode;
          render();
        });
      });
      const more = wrap.querySelector('[data-more]');
      if (more) more.addEventListener('click', () => { state.listLimit += 200; render(); });
      wrap.querySelectorAll('.relay-list .relay-mini').forEach((el) => {
        if (el.dataset.listNode === state.selected) el.scrollIntoView({ block: 'nearest' });
      });
    }
    render();
    return { refresh: async (force) => { data = await AL.fetchRelayMap(force || true); render(); } };
  };

  AL.renderLeaderboard = async function (container, opts) {
    opts = opts || {};
    let period = opts.period || 'all';
    container.innerHTML = `<div class="leaderboard"><div class="empty-state" style="padding:28px"><p>正在加载贡献值排行榜…</p></div></div>`;
    async function load() {
      let data;
      try {
        data = await AL.api('/api/v1/public/leaderboard?period=' + period);
      } catch (e) {
        container.innerHTML = `<div class="empty-state"><p>排行榜加载失败：${AL.esc(e.message)}</p></div>`;
        return;
      }
      const rows = data.entries || [];
      const html = rows.length
        ? rows
            .map((r, i) => {
              const av = r.avatar_url ? `<img src="${AL.esc(r.avatar_url)}" alt="">` : AL.esc((r.nickname || '匿').slice(0, 1));
              return `<div class="lb-row ${i < 3 ? 'top' + (i + 1) : ''}">
                <div class="lb-rank">${r.rank}</div>
                <div class="lb-avatar">${av}</div>
                <div class="grow">
                  <div class="lb-name">${AL.esc(r.nickname)} ${r.anonymous ? '<span class="badge badge-gray" style="font-size:10px;padding:0 5px">匿名</span>' : ''}</div>
                  <div class="lb-sub">${(r.node_names || []).map(AL.esc).join(' · ') || '社区中继贡献者'}</div>
                </div>
                <div class="lb-score">${AL.fmtScore(r.contribution_score)}<small>${AL.fmtBytes(r.valid_bytes)} 有效转发</small></div>
              </div>`;
            })
            .join('')
        : `<div class="empty-state" style="padding:28px"><p>暂无贡献记录，开启中继贡献即可登榜</p></div>`;
      container.innerHTML = `<div class="row between mb-8">
          <div class="seg" style="display:inline-flex;background:var(--bg-soft);border:1px solid var(--border);border-radius:9px;padding:2px;gap:2px">
            <button class="btn btn-sm ${period === 'all' ? 'btn-primary' : 'btn-ghost'}" data-period="all" style="padding:3px 10px">总榜</button>
            <button class="btn btn-sm ${period === 'month' ? 'btn-primary' : 'btn-ghost'}" data-period="month" style="padding:3px 10px">月榜</button>
          </div>
          <span class="muted" style="font-size:11.5px">按贡献值排序</span>
        </div>
        <div class="leaderboard">${html}</div>
        <p class="muted" style="font-size:11px;margin:10px 0 0">贡献值 = 有效转发字节 × 区域稀缺系数 × 在线稳定性系数 · 已剔除同账号互刷流量</p>`;
      container.querySelectorAll('[data-period]').forEach((b) =>
        b.addEventListener('click', () => {
          period = b.dataset.period;
          load();
        })
      );
    }
    await load();
    return { reload: load };
  };
})();
