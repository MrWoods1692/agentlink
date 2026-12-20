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
  const CONGESTION_COLOR = { free: 'var(--ok)', mid: 'var(--warn)', high: 'var(--danger)' };
  const MAP_STYLE_ID = 'relay-map-local-styles';
  const nodeId = (id) => String(id);

  function installMapStyles() {
    if (document.getElementById(MAP_STYLE_ID)) return;
    const style = document.createElement('style');
    style.id = MAP_STYLE_ID;
    style.textContent = `
      .map-canvas-wrap { touch-action: pan-y; }
      .map-canvas-wrap.is-dragging { cursor: grabbing; }
      .map-world { transform-box: fill-box; }
      .map-hit-area { fill: transparent; stroke: none; pointer-events: all; }
      .map-node, .map-cluster { outline: none; -webkit-tap-highlight-color: transparent; }
      .map-node .node-core, .map-cluster .cluster-core { transition: transform .16s ease, opacity .16s ease; }
      .map-node:hover .node-core, .map-node:focus-visible .node-core,
      .map-cluster:hover .cluster-core, .map-cluster:focus-visible .cluster-core { transform: scale(1.16); }
      .map-node:focus-visible .node-focus, .map-cluster:focus-visible .node-focus { opacity: 1; }
      .map-node .node-focus, .map-cluster .node-focus { fill: none; stroke: #007aff; stroke-width: 2.5; opacity: 0; }
      .map-node.is-selected .node-focus { opacity: 1; }
      .map-node.is-offline .node-core { opacity: .62; }
      .map-node.is-offline .offline-mark { stroke: var(--panel); stroke-width: 1.4; }
      .map-node .halo { transform-box: fill-box; transform-origin: center; }
      .map-zoom-controls { position: absolute; right: 10px; bottom: 10px; z-index: 4; display: flex; gap: 5px; }
      .map-zoom-controls button { display: grid; place-items: center; width: 36px; height: 36px; padding: 0; border: 1px solid var(--border); border-radius: 9px; background: var(--panel); color: var(--text); box-shadow: 0 2px 8px rgba(0,0,0,.08); cursor: pointer; font: 600 19px/1 var(--font-sans); }
      .map-zoom-controls button:hover { border-color: #007aff; color: #007aff; }
      .map-zoom-controls button:active { transform: scale(.96); }
      .map-zoom-controls button:disabled { opacity: .4; cursor: default; }
      .map-zoom-controls [data-map-reset] { font-size: 12px; width: 44px; }
      .map-status { margin: 8px 2px 0; min-height: 17px; font-size: 12px; color: var(--muted); }
      .map-selection { color: #007aff; }
      .map-toolbar button, .map-toolbar select, .relay-mini { -webkit-tap-highlight-color: transparent; }
      .map-toolbar button:focus-visible, .map-toolbar select:focus-visible, .relay-mini:focus-visible { outline: 2px solid #007aff; outline-offset: 2px; }
      @media (max-width: 700px) {
        .map-canvas-wrap { overflow: hidden; }
        .map-canvas-wrap svg { min-width: 0; }
        .map-zoom-controls { right: 8px; bottom: 8px; }
        .map-zoom-controls button { width: 40px; height: 40px; }
        .map-toolbar .seg button { min-height: 38px; }
        .map-toolbar select { min-height: 38px; }
        .relay-mini { min-height: 44px; }
      }
      @media (prefers-reduced-motion: no-preference) {
        .map-node.is-online .halo { animation: nodePulse 2.8s ease-out infinite; }
      }
    `;
    document.head.appendChild(style);
  }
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
    installMapStyles();
    const state = { type: 'all', region: 'all', selected: null, listLimit: opts.compact ? 6 : 200, zoom: 1, x: 0, y: 0 };
    const wrap = document.createElement('div');
    wrap.className = 'relay-layout';
    container.innerHTML = '';
    container.appendChild(wrap);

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

    function updateTransform() {
      const world = wrap.querySelector('.map-world');
      if (world) world.setAttribute('transform', `translate(${state.x} ${state.y}) scale(${state.zoom})`);
      const zoomIn = wrap.querySelector('[data-map-zoom="in"]');
      const zoomOut = wrap.querySelector('[data-map-zoom="out"]');
      if (zoomIn) zoomIn.disabled = state.zoom >= 4;
      if (zoomOut) zoomOut.disabled = state.zoom <= 1;
    }

    function setZoom(nextZoom, anchorX, anchorY) {
      const oldZoom = state.zoom;
      const zoom = Math.max(1, Math.min(4, nextZoom));
      const ax = anchorX == null ? 500 : anchorX;
      const ay = anchorY == null ? 240 : anchorY;
      if (oldZoom === zoom) return;
      state.x = ax - ((ax - state.x) / oldZoom) * zoom;
      state.y = ay - ((ay - state.y) / oldZoom) * zoom;
      state.zoom = zoom;
      if (zoom === 1) { state.x = 0; state.y = 0; }
      else {
        state.x = Math.max(1000 * (1 - zoom), Math.min(0, state.x));
        state.y = Math.max(480 * (1 - zoom), Math.min(0, state.y));
      }
      updateTransform();
    }

    function render(focusId) {
      const nodes = filtered();
      const s = data.summary;
      const clusters = new Map();
      nodes.forEach((n) => {
        const key = n.region_city + '|' + n.geo_lat.toFixed(1) + '|' + n.geo_lng.toFixed(1);
        if (!clusters.has(key)) clusters.set(key, []);
        clusters.get(key).push(n);
      });
      let svg = `<svg viewBox="0 0 1000 480" xmlns="http://www.w3.org/2000/svg" role="group" aria-label="全球中继节点分布地图，使用加减按钮缩放，Tab 键浏览节点"><g class="map-world">`;
      for (let x = 0; x <= 1000; x += 1000 / 12) svg += `<line class="map-grid-line" x1="${x}" y1="0" x2="${x}" y2="480"/>`;
      for (let y = 0; y <= 480; y += 60) svg += `<line class="map-grid-line" x1="0" y1="${y}" x2="1000" y2="${y}"/>`;
      CONTINENTS.forEach((pts) => { svg += `<path class="map-continent" d="${poly(pts)}"/>`; });
      // lat/lng guide labels
      svg += `<text x="24" y="466" fill="var(--muted)" font-size="10" font-family="ui-monospace, monospace">-180°</text><text x="936" y="466" fill="var(--muted)" font-size="10" font-family="ui-monospace, monospace">180°</text>`;
      clusters.forEach((group, key) => {
        const n0 = group[0];
        const [x, y] = project(n0.geo_lat, n0.geo_lng);
        const online = group.filter((g) => g.status === 'online');
        const worst = online.length ? Math.max(...online.map((g) => g.congestion_level)) : 100;
        if (group.length > 1) {
          const color = online.length ? CONGESTION_COLOR[congKey(worst)] : 'var(--muted)';
          svg += `<g class="map-cluster" data-cluster="${AL.esc(key)}" transform="translate(${x.toFixed(1)},${y.toFixed(1)})" role="button" tabindex="0" aria-label="${AL.esc(group[0].region_city)}，${group.length} 个节点，查看清单">
            <circle class="map-hit-area" r="23"/>
            <circle class="node-focus" r="18"/>
            <g class="cluster-core">
              <circle r="20" fill="${color}" opacity=".12"/>
              <circle r="13" fill="var(--panel)" stroke="${color}" stroke-width="1.6"/>
              <text text-anchor="middle" dy="3.5" font-size="11" font-weight="700" fill="${color}" font-family="ui-monospace, monospace">${group.length}</text>
            </g>
          </g>`;
        } else {
          const n = group[0];
          const isOfficial = n.is_official;
          const isOnline = n.status === 'online';
          const color = isOfficial ? '#007aff' : isOnline ? CONGESTION_COLOR[congKey(n.congestion_level)] : 'var(--offline)';
          const id = nodeId(n.id);
          const selected = state.selected === id;
          const label = `${n.node_name}，${n.region_city}，${isOfficial ? '官方' : '社区'}，${isOnline ? '在线，' + AL.congLabel(n.congestion_level) : '离线'}`;
          if (isOfficial) {
            svg += `<g class="map-node ${isOnline ? 'is-online' : 'is-offline'} ${selected ? 'is-selected' : ''}" data-node="${AL.esc(id)}" transform="translate(${x.toFixed(1)},${y.toFixed(1)})" role="button" tabindex="0" aria-pressed="${selected}" aria-label="${AL.esc(label)}">
              <circle class="map-hit-area" r="18"/>
              <circle class="node-focus" r="14"/>
              <g class="node-core">
                ${isOnline ? `<circle class="halo" r="10" fill="none" stroke="${color}" stroke-width="1.4"/>` : ''}
                <rect x="-6.5" y="-6.5" width="13" height="13" rx="1.5" transform="rotate(45)" fill="${color}" stroke="var(--panel)" stroke-width="1.2"/>
                <circle r="2.2" fill="var(--panel)"/>
                ${isOnline ? '' : '<path class="offline-mark" d="M-4 -4L4 4M4 -4L-4 4" fill="none"/>'}
              </g>
            </g>`;
          } else {
            const r = Math.max(4.5, Math.min(8.5, 4.5 + Math.log10(Math.max(1, n.bandwidth_limit_mbps)) * 1.1));
            svg += `<g class="map-node ${isOnline ? 'is-online' : 'is-offline'} ${selected ? 'is-selected' : ''}" data-node="${AL.esc(id)}" transform="translate(${x.toFixed(1)},${y.toFixed(1)})" role="button" tabindex="0" aria-pressed="${selected}" aria-label="${AL.esc(label)}">
              <circle class="map-hit-area" r="18"/>
              <circle class="node-focus" r="${Math.max(14, r + 6)}"/>
              <g class="node-core">
                ${isOnline && n.congestion_level < 45 ? `<circle class="halo" r="${r + 3}" fill="none" stroke="${color}" stroke-width="1.2"/>` : ''}
                <circle r="${r}" fill="${color}" stroke="var(--panel)" stroke-width="1.2"/>
                ${isOnline ? '' : '<path class="offline-mark" d="M-3 -3L3 3M3 -3L-3 3" fill="none"/>'}
              </g>
            </g>`;
          }
        }
      });
      svg += '</g></svg>';

      const listRows = nodes
        .slice()
        .sort((a, b) => (b.status === 'online') - (a.status === 'online') || a.congestion_level - b.congestion_level)
        .slice(0, state.listLimit)
        .map((n) => {
          const id = nodeId(n.id);
          const c = n.is_official ? '#007aff' : n.status === 'online' ? CONGESTION_COLOR[congKey(n.congestion_level)] : 'var(--offline)';
          return `<button type="button" class="relay-mini ${state.selected === id ? 'active' : ''} ${n.status === 'online' ? '' : 'is-offline'}" data-list-node="${AL.esc(id)}" aria-pressed="${state.selected === id}" style="width:100%;text-align:left;color:var(--text)">
            <span class="rm-dot ${n.is_official ? 'official' : ''}" style="background:${c};${n.status === 'online' ? '' : 'opacity:.55'}"></span>
            <span class="rm-name">${AL.esc(n.node_name)}</span>
            <span class="rm-region">${AL.esc(n.region_city)} · ${n.is_official ? '官方' : '社区'} · ${n.status === 'online' ? AL.congLabel(n.congestion_level) : '离线'}</span>
          </button>`;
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
            <span class="muted" style="font-size:11.5px;margin-left:auto">城市级脱敏坐标</span>
          </div>
          <div class="map-canvas-wrap">
            ${svg}
            <div class="map-zoom-controls" role="group" aria-label="地图缩放控制">
              <button type="button" data-map-zoom="in" aria-label="放大地图" title="放大">+</button>
              <button type="button" data-map-zoom="out" aria-label="缩小地图" title="缩小">−</button>
              <button type="button" data-map-reset aria-label="复位地图缩放" title="复位">复位</button>
            </div>
            <div class="map-tooltip" id="map-tooltip"></div>
          </div>
          <div class="map-status" role="status" aria-live="polite">${state.selected ? '<span class="map-selection">再次点击可取消选择</span>' : '点击节点查看连接质量'}</div>
          <div class="map-meta">
            <span>节点 <b>${s.total}</b></span>
            <span>官方 <b>${s.official}</b></span>
            <span>社区 <b>${s.community}</b></span>
            <span>在线 <b>${s.online}</b></span>
            <span>空闲节点 <b>${s.free}</b></span>
            <span>在线带宽上限 <b>${Number(s.online_bandwidth_mbps || 0).toFixed(0)}</b> Mbps</span>
          </div>
          <div class="legend">
            <span><i style="background:#007aff" class="dia"></i>官方节点（菱形）</span>
            <span><i style="background:var(--ok)"></i>社区 · 空闲</span>
            <span><i style="background:var(--warn)"></i>社区 · 适中</span>
            <span><i style="background:var(--danger)"></i>社区 · 拥挤</span>
            <span><i style="background:var(--muted)"></i>离线 / 停用</span>
          </div>
        </div>
        <div class="card tight">
          <div class="row between mb-8"><span class="section-title" style="margin:0">节点清单 · 实时拥挤度</span><span class="muted" style="font-size:11.5px">${nodes.length} 个节点</span></div>
          <div class="relay-list" id="relay-node-list">${listRows || '<div class="empty-state" style="padding:28px"><p>当前筛选条件下没有中继节点</p></div>'}</div>
          ${nodes.length > state.listLimit ? `<button class="btn btn-sm btn-block mt-8" data-more>加载更多节点</button>` : ''}
        </div>`;

      // events
      wrap.querySelectorAll('[data-type]').forEach((b) => {
        b.setAttribute('aria-pressed', String(state.type === b.dataset.type));
        b.addEventListener('click', () => {
          state.type = b.dataset.type;
          render();
        });
      });
      const regionSel = wrap.querySelector('[data-filter="region"]');
      regionSel.value = state.region;
      regionSel.addEventListener('change', () => {
        state.region = regionSel.value;
        render();
      });
      if (AL.enhanceSelects) AL.enhanceSelects(wrap);
      const tooltip = wrap.querySelector('#map-tooltip');
      const canvasWrap = wrap.querySelector('.map-canvas-wrap');
      const mapSvg = canvasWrap.querySelector('svg');
      updateTransform();
      wrap.querySelectorAll('[data-map-zoom]').forEach((button) => {
        button.addEventListener('click', () => setZoom(state.zoom + (button.dataset.mapZoom === 'in' ? 1 : -1)));
      });
      wrap.querySelector('[data-map-reset]').addEventListener('click', () => setZoom(1));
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
        const color = n.is_official ? '#007aff' : n.status === 'online' ? CONGESTION_COLOR[congKey(n.congestion_level)] : 'var(--offline)';
        return `<div class="mt-title"><span style="width:8px;height:8px;border-radius:${n.is_official ? '2px' : '50%'};background:${color};display:inline-block"></span>${AL.esc(n.node_name)}</div>
          <div class="muted" style="font-size:11px">${AL.esc(n.region_city)}, ${AL.esc(n.region_country)} · ${n.is_official ? '官方节点' : '社区节点'} · 贡献者 ${AL.esc(n.owner_display)}</div>
          <div class="mt-row"><span>状态</span><b>${n.status === 'online' ? '在线' : '离线'} · ${AL.congLabel(n.congestion_level)} ${n.congestion_level}%</b></div>
          <div class="mt-row"><span>带宽上限</span><b>${Number(n.bandwidth_limit_mbps || 0).toFixed(0)} Mbps</b></div>
          <div class="mt-row"><span>实时负载</span><b>${Number(n.measured_mbps || 0).toFixed(1)} Mbps</b></div>
          <div class="mt-row"><span>稳定在线</span><b>${AL.fmtDuration(n.stable_online_seconds)}</b></div>
          <div class="mt-row"><span>延迟状态</span><b>${AL.esc(n.latency_status)}</b></div>
          <div class="mt-row"><span>区域稀缺系数</span><b>${Number(n.region_scarcity_factor || 1).toFixed(2)}</b></div>`;
      };
      const showTip = (el, html, ev) => {
        tooltip.innerHTML = html;
        tooltip.classList.add('show');
        if (ev) positionTip(ev);
        else {
          const er = el.getBoundingClientRect();
          positionTip({ clientX: er.left + er.width / 2, clientY: er.top });
        }
      };
      const hideTip = () => tooltip.classList.remove('show');
      const activateOnKeyboard = (el, handler) => {
        el.addEventListener('keydown', (ev) => {
          if (ev.key === 'Enter' || ev.key === ' ') { ev.preventDefault(); handler(); }
        });
      };
      wrap.querySelectorAll('.map-node').forEach((el) => {
        const n = data.nodes.find((item) => nodeId(item.id) === el.dataset.node);
        if (!n) return;
        const select = () => {
          state.selected = state.selected === nodeId(n.id) ? null : nodeId(n.id);
          render(el.dataset.node);
        };
        el.addEventListener('mouseenter', (ev) => showTip(el, tipHtml(n), ev));
        el.addEventListener('mousemove', positionTip);
        el.addEventListener('mouseleave', hideTip);
        el.addEventListener('focus', () => showTip(el, tipHtml(n)));
        el.addEventListener('blur', hideTip);
        el.addEventListener('click', select);
        activateOnKeyboard(el, select);
      });
      wrap.querySelectorAll('.map-cluster').forEach((el) => {
        const key = el.dataset.cluster;
        const group = clusters.get(key) || [];
        const clusterTip = () => `<div class="mt-title">${AL.esc(group[0].region_city)} · ${group.length} 个同城节点</div>` + group.slice(0, 5).map((n) => `<div class="mt-row"><span>${AL.esc(n.node_name)}</span><b style="color:${n.is_official ? '#007aff' : AL.congColor(n.congestion_level)}">${n.status === 'online' ? AL.congLabel(n.congestion_level) : '离线'}</b></div>`).join('') + (group.length > 5 ? `<div class="muted" style="font-size:11px;margin-top:4px">还有 ${group.length - 5} 个节点…</div>` : '');
        const zoomCluster = () => setZoom(Math.min(4, state.zoom + 1));
        el.addEventListener('mouseenter', (ev) => showTip(el, clusterTip(), ev));
        el.addEventListener('mousemove', positionTip);
        el.addEventListener('mouseleave', hideTip);
        el.addEventListener('focus', () => showTip(el, clusterTip()));
        el.addEventListener('blur', hideTip);
        el.addEventListener('click', zoomCluster);
        activateOnKeyboard(el, zoomCluster);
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

      let drag = null;
      let dragged = false;
      const svgPoint = (ev) => {
        const point = mapSvg.createSVGPoint();
        point.x = ev.clientX;
        point.y = ev.clientY;
        return point.matrixTransform(mapSvg.getScreenCTM().inverse());
      };
      mapSvg.addEventListener('wheel', (ev) => {
        if (!ev.ctrlKey && !ev.metaKey) return;
        ev.preventDefault();
        const p = svgPoint(ev);
        setZoom(state.zoom + (ev.deltaY < 0 ? 0.5 : -0.5), p.x, p.y);
      }, { passive: false });
      mapSvg.addEventListener('pointerdown', (ev) => {
        if (state.zoom <= 1 || ev.button !== 0 || ev.target.closest('.map-node,.map-cluster')) return;
        drag = { id: ev.pointerId, x: ev.clientX, y: ev.clientY, tx: state.x, ty: state.y };
        dragged = false;
        mapSvg.setPointerCapture(ev.pointerId);
      });
      mapSvg.addEventListener('pointermove', (ev) => {
        if (!drag || drag.id !== ev.pointerId) return;
        if (ev.pointerType === 'touch' && Math.abs(ev.clientY - drag.y) > Math.abs(ev.clientX - drag.x) && !dragged) {
          drag = null;
          return;
        }
        if (ev.cancelable) ev.preventDefault();
        const rect = mapSvg.getBoundingClientRect();
        const dx = (ev.clientX - drag.x) * 1000 / rect.width;
        const dy = (ev.clientY - drag.y) * 480 / rect.height;
        if (Math.abs(dx) + Math.abs(dy) > 4) dragged = true;
        state.x = Math.max(1000 * (1 - state.zoom), Math.min(0, drag.tx + dx));
        state.y = Math.max(480 * (1 - state.zoom), Math.min(0, drag.ty + dy));
        canvasWrap.classList.add('is-dragging');
        updateTransform();
      });
      const endDrag = () => {
        drag = null;
        canvasWrap.classList.remove('is-dragging');
        if (dragged) {
          const suppress = (ev) => { ev.preventDefault(); ev.stopPropagation(); };
          mapSvg.addEventListener('click', suppress, { capture: true, once: true });
          setTimeout(() => mapSvg.removeEventListener('click', suppress, { capture: true }), 0);
        }
      };
      mapSvg.addEventListener('pointerup', endDrag);
      mapSvg.addEventListener('pointercancel', endDrag);
      if (focusId) {
        const selected = wrap.querySelector(`[data-node="${CSS.escape(focusId)}"]`);
        if (selected) selected.focus({ preventScroll: true });
      }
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
                  <div class="lb-name">${AL.esc(r.nickname)}</div>
                  <div class="lb-sub">${(r.node_names || []).map(AL.esc).join(' · ')}</div>
                </div>
                <div class="lb-score">${AL.fmtScore(r.contribution_score)}<small>${AL.fmtBytes(r.valid_bytes)} 有效转发</small></div>
              </div>`;
            })
            .join('')
        : `<div class="empty-state" style="padding:28px"><p>暂无贡献记录，开启中继贡献即可登榜</p></div>`;
      container.innerHTML = `<div class="row between mb-8">
          <div class="seg">
            <button class="${period === 'all' ? 'active' : ''}" data-period="all">总榜</button>
            <button class="${period === 'month' ? 'active' : ''}" data-period="month">月榜</button>
          </div>
          <span class="muted" style="font-size:11.5px">${rows.length} 位节点贡献者</span>
        </div>
        <div class="leaderboard">${html}</div>
        `;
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
