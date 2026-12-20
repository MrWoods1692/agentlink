(function () {
  const AL = (window.AL = window.AL || {});
  AL.state = {
    site: null,
    me: null,
    csrf: null,
    unread: 0,
    theme: localStorage.getItem('al_theme') || 'system',
    pageCache: {},
  };

  AL.esc = function (s) {
    return String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  };

  AL.icon = function (name, size) {
    const s = size || 18;
    const paths = {
      home: '<path d="M3 10.5 12 3l9 7.5"/><path d="M5 9.5V21h14V9.5"/><path d="M9.5 21v-6h5v6"/>',
      key: '<circle cx="7.5" cy="15.5" r="3.5"/><path d="M10 13 20 3"/><path d="M15 8l3 3"/><path d="M18 5l2.5 2.5"/>',
      terminal: '<rect x="2.5" y="4" width="19" height="16" rx="2.5"/><path d="M7 9l3 3-3 3"/><path d="M12.5 15H17"/>',
      shield: '<path d="M12 3 4.5 6v5.5c0 4.6 3.2 8 7.5 9.5 4.3-1.5 7.5-4.9 7.5-9.5V6L12 3z"/><path d="m9 12 2.2 2.2L15.2 10"/>',
      globe: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18"/><path d="M12 3c2.8 2.6 4.2 5.6 4.2 9s-1.4 6.4-4.2 9c-2.8-2.6-4.2-5.6-4.2-9S9.2 5.6 12 3z"/>',
      file: '<path d="M6 3h8l4.5 4.5V21H6z"/><path d="M14 3v5h4.5"/><path d="M9 12h6M9 16h6"/>',
      sparkles: '<path d="M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8L12 3z"/><path d="M18.5 15.5l.8 2.2 2.2.8-2.2.8-.8 2.2-.8-2.2-2.2-.8 2.2-.8.8-2.2z"/>',
      sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>',
      moon: '<path d="M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5z"/>',
      monitor: '<rect x="3" y="4" width="18" height="13" rx="2"/><path d="M8 21h8M12 17v4"/>',
      bell: '<path d="M6 9a6 6 0 0 1 12 0c0 5 2 6 2 6H4s2-1 2-6z"/><path d="M10 20a2.2 2.2 0 0 0 4 0"/>',
      user: '<circle cx="12" cy="8" r="4"/><path d="M4.5 21c.8-4 3.8-6 7.5-6s6.7 2 7.5 6"/>',
      settings: '<circle cx="12" cy="12" r="3.2"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.6 1.7 1.7 0 0 0-1.9.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.6-1.1 1.7 1.7 0 0 0-.3-1.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.9.3h.1a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.9-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.9v.1a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>',
      logout: '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><path d="M16 17l5-5-5-5"/><path d="M21 12H9"/>',
      plus: '<path d="M12 5v14M5 12h14"/>',
      refresh: '<path d="M20 11a8 8 0 1 0-2.3 6.3"/><path d="M20 4v7h-7"/>',
      trash: '<path d="M4 7h16"/><path d="M9 7V4h6v3"/><path d="M6 7l1 14h10l1-14"/><path d="M10 11v6M14 11v6"/>',
      edit: '<path d="M4 20h4l11-11-4-4L4 16v4z"/><path d="M13.5 6.5l4 4"/>',
      copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
      check: '<path d="M4 12.5l5 5L20 6.5"/>',
      x: '<path d="M6 6l12 12M18 6L6 18"/>',
      download: '<path d="M12 3v12"/><path d="M7 10l5 5 5-5"/><path d="M4 20h16"/>',
      cpu: '<rect x="7" y="7" width="10" height="10" rx="2"/><path d="M10 2v5M14 2v5M10 17v5M14 17v5M2 10h5M2 14h5M17 10h5M17 14h5"/>',
      server: '<rect x="3" y="4" width="18" height="7" rx="2"/><rect x="3" y="13" width="18" height="7" rx="2"/><path d="M7 7.5h.01M7 16.5h.01"/>',
      activity: '<path d="M3 12h4l3-8 4 16 3-8h4"/>',
      zap: '<path d="M13 2 4 14h7l-1 8 9-12h-7l1-8z"/>',
      lock: '<rect x="4" y="10" width="16" height="11" rx="2.5"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/>',
      link: '<path d="M10 13a5 5 0 0 0 7.5.5l2-2a5 5 0 0 0-7-7l-1.2 1.2"/><path d="M14 11a5 5 0 0 0-7.5-.5l-2 2a5 5 0 0 0 7 7l1.2-1.2"/>',
      external: '<path d="M14 4h6v6"/><path d="M20 4l-9 9"/><path d="M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"/>',
      search: '<circle cx="11" cy="11" r="7"/><path d="M20 20l-4-4"/>',
      menu: '<path d="M4 7h16M4 12h16M4 17h16"/>',
      alert: '<path d="M12 3 2.5 20h19L12 3z"/><path d="M12 10v4.5M12 17.5h.01"/>',
      mail: '<rect x="3" y="5" width="18" height="14" rx="2.5"/><path d="m4 7 8 6 8-6"/>',
      play: '<path d="M7 4.5v15l12-7.5-12-7.5z"/>',
      clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3.5 2"/>',
      wifi: '<path d="M2.5 9a14 14 0 0 1 19 0"/><path d="M6 12.5a8.5 8.5 0 0 1 12 0"/><path d="M9.5 16a4 4 0 0 1 5 0"/><path d="M12 19.5h.01"/>',
      package: '<path d="M3.5 7.5 12 3l8.5 4.5v9L12 21l-8.5-4.5v-9z"/><path d="M3.5 7.5 12 12l8.5-4.5"/><path d="M12 12v9"/>',
      users: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20c.6-3.6 3.2-5.5 6.5-5.5s5.9 1.9 6.5 5.5"/><path d="M16 4.5a3.5 3.5 0 0 1 0 7"/><path d="M18 14.7c2 .7 3.3 2.4 3.8 5.3"/>',
      chart: '<path d="M4 20V10M10 20V4M16 20v-7M22 20H2"/>',
      layers: '<path d="m12 3 9 5-9 5-9-5 9-5z"/><path d="m3 13 9 5 9-5"/><path d="m3 17 9 5 9-5"/>',
      router: '<rect x="3" y="13" width="18" height="7" rx="2"/><path d="M7 16.5h.01M10.5 16.5h.01"/><path d="M12 13V8"/><path d="M8.5 6.5a5 5 0 0 1 7 0"/>',
      chevron: '<path d="m9 5 7 7-7 7"/>',
      windows: '<path d="m3 5 8-1v8H3zm10-1 8-1v9h-8zM3 14h8v8l-8-1zm10 0h8v9l-8-1z"/>',
      apple: '<path d="M15.5 7.5c-2 0-2.7 1-4 1s-2.2-1-4-1C4 7.5 2 11 4.5 15.5c1.3 2.5 2.2 5 4 5 1.4 0 1.8-.9 3.5-.9s2.1.9 3.5.9c1.7 0 2.9-2.5 4-5-3.4-1.4-3.4-6.2 0-7.3-.9-1.5-2.3-2.7-4-2.7z"/><path d="M14.5 2c.2 2-1.3 3.7-3.5 4 0-2 1.5-3.7 3.5-4z"/>',
      linux: '<path d="M8.5 9C7 11 6.5 13 7 15l-3 4c-1 2 2 2.5 4 2h8c2 .5 5 0 4-2l-3-4c.5-2 0-4-1.5-6z"/><path d="M8.5 10C6 7 7.5 2 12 2s6 5 3.5 8"/><circle cx="10" cy="7" r=".5" fill="currentColor"/><circle cx="14" cy="7" r=".5" fill="currentColor"/><path d="m11 9 1 1 1-1M9 16h6"/>',
    };
    const p = paths[name] || paths.sparkles;
    return `<svg width="${s}" height="${s}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${p}</svg>`;
  };

  AL.brandMark = function () {
    return `<img class="brand-mark" src="/assets/logo.svg" width="28" height="28" alt="AgentLink Logo">`;
  };

  AL.osIcon = function (device, size) {
    const info = typeof device === 'string' ? device : (device && device.os_info) || (device && device.device_type) || '';
    const os = /windows|win32|win64|桌面/i.test(info) ? 'windows' : /mac|darwin|ios|iphone|ipad/i.test(info) ? 'apple' : 'linux';
    return `<span class="os-icon os-${os}" title="${AL.esc(info || '设备系统')}">${AL.icon(os, size || 18)}</span>`;
  };

  // Lightweight, dependency-free dashboard primitives.
  AL.donut = function (segments, options) {
    const opts = options || {};
    const total = segments.reduce((sum, item) => sum + Math.max(0, Number(item.value) || 0), 0);
    const radius = 40;
    const circumference = 2 * Math.PI * radius;
    let offset = 0;
    const rings = segments.map((item) => {
      const length = total ? Math.max(0, Number(item.value) || 0) / total * circumference : 0;
      const circle = `<circle cx="60" cy="60" r="${radius}" fill="none" stroke="${item.color}" stroke-width="12" stroke-dasharray="${length} ${circumference - length}" stroke-dashoffset="${-offset}"><title>${AL.esc(item.label)}: ${AL.esc(item.value)}</title></circle>`;
      offset += length;
      return circle;
    }).join('');
    return `<div class="dashboard-donut"><svg viewBox="0 0 120 120" role="img" aria-label="${AL.esc(opts.label || '')}"><circle cx="60" cy="60" r="${radius}" fill="none" stroke="var(--surface-secondary)" stroke-width="12"/>${rings}</svg><div class="dashboard-donut-value"><strong>${AL.esc(opts.value ?? total)}</strong><span>${AL.esc(opts.label || '')}</span></div></div>`;
  };

  AL.sparkline = function (values, options) {
    const opts = options || {};
    const points = (values || []).map((value) => Math.max(0, Number(value) || 0));
    if (!points.length) return '<div class="muted center dashboard-empty">暂无趋势数据</div>';
    const width = 520, height = 150, left = 8, right = 8, top = 12, bottom = 12;
    const max = Math.max(1, ...points);
    const coords = points.map((value, index) => {
      const x = points.length === 1 ? width / 2 : left + index / (points.length - 1) * (width - left - right);
      const y = height - bottom - value / max * (height - top - bottom);
      return [x, y];
    });
    const path = coords.map(([x, y], index) => `${index ? 'L' : 'M'}${x.toFixed(1)},${y.toFixed(1)}`).join(' ');
    const area = `${path} L${coords[coords.length - 1][0]},${height} L${coords[0][0]},${height} Z`;
    return `<svg class="dashboard-sparkline" viewBox="0 0 ${width} ${height}" preserveAspectRatio="none" role="img" aria-label="${AL.esc(opts.label || '趋势图')}"><path d="${area}" fill="${opts.color || 'var(--primary)'}" opacity=".1"/><path d="${path}" fill="none" stroke="${opts.color || 'var(--primary)'}" stroke-width="2.5" vector-effect="non-scaling-stroke" stroke-linecap="round" stroke-linejoin="round"/>${coords.map(([x, y], i) => `<circle cx="${x}" cy="${y}" r="3" fill="${opts.color || 'var(--primary)'}"><title>${AL.esc((opts.labels || [])[i] || '')}: ${AL.esc(points[i])}</title></circle>`).join('')}</svg>`;
  };

  AL.chartLegend = function (items) {
    return `<div class="chart-legend">${items.map((item) => `<span><i style="background:${item.color}"></i>${AL.esc(item.label)}<b>${AL.esc(item.value)}</b></span>`).join('')}</div>`;
  };

  // Native selects remain the form model; this adds mouse, touch and keyboard UI.
  AL.enhanceSelects = function (root) {
    (root || document).querySelectorAll('select.select:not([data-enhanced])').forEach((select) => {
      select.dataset.enhanced = 'true';
      const wrap = document.createElement('div'); wrap.className = 'al-select';
      const button = document.createElement('button'); button.type = 'button'; button.className = 'al-select-trigger';
      const menu = document.createElement('div'); menu.className = 'al-select-menu'; menu.setAttribute('role', 'listbox'); menu.hidden = true;
      const menuId = `al-select-${AL.enhanceSelects.nextId = (AL.enhanceSelects.nextId || 0) + 1}`;
      menu.id = menuId;
      button.setAttribute('aria-controls', menuId);
      button.setAttribute('aria-haspopup', 'listbox');
      select.parentNode.insertBefore(wrap, select); wrap.append(select, button, menu);
      const close = () => { menu.hidden = true; wrap.classList.remove('open'); button.setAttribute('aria-expanded', 'false'); };
      const sync = () => {
        const option = select.options[select.selectedIndex];
        button.innerHTML = `<span>${AL.esc(option ? option.text : '请选择')}</span>${AL.icon('chevron', 14)}`;
        button.disabled = select.disabled;
        menu.innerHTML = Array.from(select.options).map((o, i) => `<button type="button" role="option" data-index="${i}" aria-selected="${o.selected}" ${o.disabled ? 'disabled' : ''}>${AL.esc(o.text)}${AL.icon('check', 14)}</button>`).join('');
      };
      button.setAttribute('aria-expanded', 'false'); button.setAttribute('aria-label', select.getAttribute('aria-label') || '选择选项');
      button.addEventListener('click', () => {
        if (button.disabled) return;
        document.querySelectorAll('.al-select.open').forEach((el) => { if (el !== wrap) { el.classList.remove('open'); el.querySelector('.al-select-menu').hidden = true; } });
        menu.hidden = !menu.hidden; wrap.classList.toggle('open', !menu.hidden); button.setAttribute('aria-expanded', String(!menu.hidden));
        if (!menu.hidden) (menu.querySelector('[aria-selected="true"]') || menu.querySelector('button')).focus();
      });
      menu.addEventListener('click', (e) => {
        const item = e.target.closest('[data-index]'); if (!item) return;
        select.selectedIndex = Number(item.dataset.index); select.dispatchEvent(new Event('change', { bubbles: true })); sync(); close(); button.focus();
      });
      button.addEventListener('keydown', (e) => { if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); button.click(); } });
      menu.addEventListener('keydown', (e) => {
        const items = Array.from(menu.querySelectorAll('button:not(:disabled)'));
        const i = items.indexOf(document.activeElement);
        if (e.key === 'Escape') { e.preventDefault(); close(); button.focus(); }
        if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && items.length) { e.preventDefault(); items[(i + (e.key === 'ArrowDown' ? 1 : items.length - 1)) % items.length].focus(); }
        if (e.key === 'Tab') close();
      });
      select.addEventListener('change', sync);
      new MutationObserver(sync).observe(select, { attributes: true, childList: true, subtree: true });
      sync();
    });
  };
  document.addEventListener('click', (e) => {
    document.querySelectorAll('.al-select.open').forEach((el) => {
      if (!el.contains(e.target)) { el.classList.remove('open'); el.querySelector('.al-select-menu').hidden = true; el.querySelector('button').setAttribute('aria-expanded', 'false'); }
    });
  });

  AL.theme = {
    modes: ['light', 'dark', 'system'],
    labels: { light: '浅色', dark: '深色', system: '跟随系统' },
    icons: { light: 'sun', dark: 'moon', system: 'monitor' },
    resolved() {
      if (AL.state.theme !== 'system') return AL.state.theme;
      return window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
    },
    apply() {
      const resolved = this.resolved();
      document.documentElement.setAttribute('data-theme', resolved);
      document.documentElement.dataset.themePreference = AL.state.theme;
      const meta = document.querySelector('meta[name="theme-color"]');
      if (meta) meta.setAttribute('content', resolved === 'dark' ? '#101114' : '#F5F5F7');
    },
    init() {
      this.apply();
      if (window.matchMedia) {
        const mq = window.matchMedia('(prefers-color-scheme: dark)');
        const onChange = () => { if (AL.state.theme === 'system') this.apply(); };
        if (mq.addEventListener) mq.addEventListener('change', onChange);
        else if (mq.addListener) mq.addListener(onChange);
      }
    },
    toggle() {
      const i = this.modes.indexOf(AL.state.theme);
      AL.state.theme = this.modes[(i + 1) % this.modes.length];
      localStorage.setItem('al_theme', AL.state.theme);
      this.apply();
      if (AL.rerender) AL.rerender();
    },
    buttonHtml() {
      const mode = AL.state.theme;
      return `<button class="btn btn-icon btn-ghost" data-theme-toggle title="主题：${this.labels[mode]}（点击切换）">${AL.icon(this.icons[mode], 16)}</button>`;
    },
  };

  AL.toast = function (msg, type) {
    const root = document.getElementById('toast-root');
    if (!root) return;
    const el = document.createElement('div');
    el.className = 'toast ' + (type === 'err' ? 'err' : 'ok');
    el.innerHTML = `<span style="color:${type === 'err' ? 'var(--red)' : 'var(--emerald)'};flex:none;margin-top:1px">${AL.icon(type === 'err' ? 'alert' : 'check', 15)}</span><span>${AL.esc(msg)}</span>`;
    root.appendChild(el);
    setTimeout(() => {
      el.style.opacity = '0';
      el.style.transition = 'opacity .25s';
      setTimeout(() => el.remove(), 260);
    }, 3600);
  };

  // Accessible modal: dialog semantics, focus trap, Escape (non-sticky), scroll lock, focus restore.
  AL.modal = function (html, opts) {
    opts = opts || {};
    const root = document.getElementById('modal-root');
    const previous = document.activeElement;
    if (!root.querySelector('.modal-overlay')) {
      AL._modalReturnFocus = previous && previous.focus ? previous : null;
      AL._modalPreviousOverflow = document.body.style.overflow;
      document.body.style.overflow = 'hidden';
    }
    const overlay = document.createElement('div');
    overlay.className = 'modal-overlay';
    overlay.innerHTML = `<div class="modal ${opts.wide ? 'wide' : ''} ${opts.xwide ? 'xwide' : ''} ${opts.cls || ''}" role="dialog" aria-modal="true" tabindex="-1"${opts.label ? ` aria-label="${AL.esc(opts.label)}"` : ''}>${html}</div>`;
    const dialog = overlay.querySelector('.modal');
    const closeOne = () => {
      overlay.remove();
      if (!root.querySelector('.modal-overlay')) {
        document.body.style.overflow = AL._modalPreviousOverflow || '';
        const back = AL._modalReturnFocus;
        AL._modalReturnFocus = null;
        if (back && document.contains(back) && back.focus) back.focus();
      } else {
        const top = root.querySelector('.modal-overlay:last-child .modal');
        if (top && overlay.contains(document.activeElement) === false && document.activeElement === document.body) top.focus();
      }
    };
    overlay._close = closeOne;
    overlay.addEventListener('mousedown', (e) => {
      if (e.target === overlay && !opts.sticky) closeOne();
    });
    overlay.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && !opts.sticky) { e.preventDefault(); e.stopPropagation(); closeOne(); return; }
      if (e.key !== 'Tab') return;
      const focusables = [...dialog.querySelectorAll('a[href],button:not([disabled]),input:not([disabled]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])')].filter((el) => el.getClientRects().length);
      if (!focusables.length) { e.preventDefault(); dialog.focus(); return; }
      const first = focusables[0], last = focusables[focusables.length - 1];
      if (!dialog.contains(document.activeElement)) { e.preventDefault(); first.focus(); }
      else if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
    });
    root.appendChild(overlay);
    overlay.querySelectorAll('[data-close]').forEach((b) => b.addEventListener('click', closeOne));
    overlay.querySelectorAll('.modal-close').forEach((b) => { if (!b.hasAttribute('aria-label')) b.setAttribute('aria-label', '关闭'); });
    AL.enhanceSelects(overlay);
    if (opts.onMount) opts.onMount(overlay);
    if (!dialog.contains(document.activeElement)) {
      const firstField = dialog.querySelector('input:not([type="hidden"]),textarea,select,button:not([disabled])');
      (firstField || dialog).focus();
    }
    return overlay;
  };
  AL.closeModal = function () {
    const root = document.getElementById('modal-root');
    if (!root || !root.innerHTML) return;
    root.innerHTML = '';
    if (document.body) document.body.style.overflow = AL._modalPreviousOverflow || '';
    const back = AL._modalReturnFocus;
    AL._modalReturnFocus = null;
    if (back && document.contains(back) && back.focus) back.focus();
  };

  AL.bindMobileSidebar = function (root) {
    const sidebar = root.querySelector('.sidebar');
    const menuButton = root.querySelector('#console-menu-btn');
    const closeButton = root.querySelector('.sidebar-close');
    const overlay = root.querySelector('.sidebar-overlay');
    if (!sidebar || !menuButton || !overlay) return;
    const menuQuery = window.matchMedia('(max-width: 1024px)');
    let touchStartX = null;
    const setOpen = (open) => {
      const expanded = Boolean(open && menuQuery.matches);
      sidebar.classList.toggle('open', expanded);
      overlay.hidden = !expanded;
      sidebar.inert = menuQuery.matches && !expanded;
      menuButton.setAttribute('aria-expanded', String(expanded));
      menuButton.setAttribute('aria-label', expanded ? '收起导航' : '展开导航');
      menuButton.innerHTML = AL.icon(expanded ? 'x' : 'menu', 19);
      document.body.classList.toggle('sidebar-open', expanded);
    };
    menuButton.addEventListener('click', () => {
      setOpen(!sidebar.classList.contains('open'));
      if (sidebar.classList.contains('open') && closeButton) closeButton.focus();
    });
    overlay.addEventListener('click', () => { setOpen(false); menuButton.focus(); });
    if (closeButton) closeButton.addEventListener('click', () => { setOpen(false); menuButton.focus(); });
    sidebar.querySelectorAll('a').forEach((link) => link.addEventListener('click', () => setOpen(false)));
    root.addEventListener('keydown', (event) => {
      if (event.key === 'Escape' && sidebar.classList.contains('open')) {
        setOpen(false);
        menuButton.focus();
      }
    });
    sidebar.addEventListener('touchstart', (event) => {
      touchStartX = event.touches.length === 1 ? event.touches[0].clientX : null;
    }, { passive: true });
    sidebar.addEventListener('touchend', (event) => {
      if (touchStartX !== null && event.changedTouches[0].clientX - touchStartX < -60) {
        setOpen(false);
        menuButton.focus();
      }
      touchStartX = null;
    }, { passive: true });
    const onViewportChange = () => setOpen(false);
    menuQuery.addEventListener('change', onViewportChange);
    if (AL.registerCleanup) AL.registerCleanup(() => {
      document.body.classList.remove('sidebar-open');
      menuQuery.removeEventListener('change', onViewportChange);
    });
    setOpen(false);
  };

  AL.showBan = function (data) {
    data = data || {};
    const email = data.admin_email || (AL.state.site && AL.state.site.admin_contact_email) || '管理员邮箱未配置';
    const existing = document.querySelector('.ban-modal');
    if (existing) existing.closest('.modal-overlay').remove();
    AL.modal(
      `<div class="center">
        <div class="ban-icon" style="margin:0 auto 14px">${AL.icon('lock', 22)}</div>
        <h3 style="margin:0 0 8px;font-size:18px">账号已被管理员封禁</h3>
        <p class="muted" style="font-size:13px;margin:0 0 14px">您的账号已被管理员封禁，如需申请解封，请联系管理员邮箱：</p>
        <div class="ban-email">${AL.esc(email)}</div>
        ${data.reason ? `<div class="alert alert-warn mt-16" style="text-align:left">封禁原因：${AL.esc(data.reason)}</div>` : ''}
        ${data.banned_until ? `<p class="muted mt-12" style="font-size:12.5px">解封时间：${AL.fmtTime(data.banned_until)}</p>` : '<p class="muted mt-12" style="font-size:12.5px">封禁期限：永久（以管理员处理为准）</p>'}
        <button class="btn btn-primary btn-block mt-20" data-close>我知道了</button>
      </div>`,
      { cls: 'ban-modal', sticky: true }
    );
  };

  AL.api = async function (path, opts) {
    opts = opts || {};
    const method = opts.method || 'GET';
    const headers = Object.assign({}, opts.headers || {});
    let body = opts.body;
    if (body && !(body instanceof FormData)) {
      headers['Content-Type'] = 'application/json';
      body = JSON.stringify(body);
    }
    if (method !== 'GET' && AL.state.csrf) headers['X-CSRF-Token'] = AL.state.csrf;
    const res = await fetch(path, { method, headers, body, credentials: 'same-origin' });
    const ct = res.headers.get('content-type') || '';
    let data = null;
    if (ct.includes('application/json')) {
      data = await res.json().catch(() => ({}));
    } else {
      data = await res.text().catch(() => '');
    }
    if (!res.ok) {
      const fallback = res.status === 502 || res.status === 503 || res.status === 504
        ? '服务暂时无法连接，请稍后重试。若问题持续，请联系管理员检查服务状态。'
        : res.status === 500 ? '服务暂时无法处理请求，请稍后重试' : '请求失败，请稍后重试';
      const message = data && typeof data === 'object' && data.message ? data.message : fallback;
      const err = new Error(message);
      err.status = res.status;
      err.code = data && data.error;
      err.data = data || {};
      if (err.code === 'ACCOUNT_BANNED') {
        AL.showBan(err.data);
        AL.state.me = null;
      }
      throw err;
    }
    return data;
  };

  AL.fmtBytes = function (n) {
    n = Number(n || 0);
    if (n >= 1e12) return (n / 1e12).toFixed(2) + ' TB';
    if (n >= 1e9) return (n / 1e9).toFixed(2) + ' GB';
    if (n >= 1e6) return (n / 1e6).toFixed(2) + ' MB';
    if (n >= 1e3) return (n / 1e3).toFixed(1) + ' KB';
    return n.toFixed(0) + ' B';
  };
  AL.fmtScore = function (n) {
    n = Number(n || 0);
    if (n >= 1e12) return (n / 1e12).toFixed(2) + ' 万亿';
    if (n >= 1e8) return (n / 1e8).toFixed(2) + ' 亿';
    if (n >= 1e4) return (n / 1e4).toFixed(1) + ' 万';
    return n.toFixed(0);
  };
  AL.fmtNum = function (n) {
    n = Number(n || 0);
    if (n >= 1e8) return (n / 1e8).toFixed(1) + ' 亿';
    if (n >= 1e4) return (n / 1e4).toFixed(1) + ' 万';
    return String(n);
  };
  AL.fmtTime = function (iso) {
    if (!iso) return '-';
    const d = new Date(iso);
    if (isNaN(d.getTime())) return String(iso);
    const pad = (x) => String(x).padStart(2, '0');
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  };
  AL.timeAgo = function (iso) {
    if (!iso) return '-';
    const t = new Date(iso).getTime();
    if (isNaN(t)) return '-';
    const s = Math.max(0, Math.floor((Date.now() - t) / 1000));
    if (s < 10) return '刚刚';
    if (s < 60) return s + ' 秒前';
    if (s < 3600) return Math.floor(s / 60) + ' 分钟前';
    if (s < 86400) return Math.floor(s / 3600) + ' 小时前';
    return Math.floor(s / 86400) + ' 天前';
  };
  AL.fmtDuration = function (sec) {
    sec = Number(sec || 0);
    if (sec < 60) return sec + ' 秒';
    if (sec < 3600) return Math.floor(sec / 60) + ' 分钟';
    if (sec < 86400) return (sec / 3600).toFixed(1) + ' 小时';
    return (sec / 86400).toFixed(1) + ' 天';
  };
  AL.fmtMbps = function (n) {
    n = Number(n || 0);
    return n >= 100 ? n.toFixed(0) + ' Mbps' : n.toFixed(1) + ' Mbps';
  };
  AL.routeInfo = function (r) {
    const map = {
      lan: { label: 'LAN 直连', cls: 'badge-sky', color: 'var(--info)', icon: 'wifi' },
      p2p: { label: 'P2P 穿透', cls: 'badge-cyan', color: 'var(--accent)', icon: 'zap' },
      public: { label: '公网直连', cls: 'badge-indigo', color: 'var(--text)', icon: 'globe' },
      relay: { label: '中继转发', cls: 'badge-amber', color: 'var(--warn)', icon: 'router' },
      none: { label: '未连接', cls: 'badge-gray', color: 'var(--muted)', icon: 'clock' },
    };
    return map[r] || map.none;
  };
  AL.statusInfo = function (s) {
    const map = {
      online: { label: '在线', cls: 'badge-green' },
      offline: { label: '离线', cls: 'badge-gray' },
      unbound: { label: '未接入', cls: 'badge-amber' },
      revoked: { label: '已吊销', cls: 'badge-red' },
      bound: { label: '已绑定', cls: 'badge-sky' },
      disabled: { label: '已停用', cls: 'badge-gray' },
      banned: { label: '账号已封禁', cls: 'badge-red' },
    };
    return map[s] || { label: s || '未知', cls: 'badge-gray' };
  };

  AL.copy = async function (text, okMsg) {
    try {
      if (navigator.clipboard && window.isSecureContext) {
        await navigator.clipboard.writeText(text);
      } else {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed';
        ta.style.opacity = '0';
        document.body.appendChild(ta);
        ta.select();
        document.execCommand('copy');
        ta.remove();
      }
      AL.toast(okMsg || '已复制到剪贴板');
    } catch (e) {
      AL.toast('复制失败，请手动选择复制', 'err');
    }
  };

  AL.md = function (text, opts) {
    opts = opts || {};
    const esc = opts.escape !== false;
    let src = String(text == null ? '' : text).replace(/\r\n/g, '\n');
    if (esc) src = AL.esc(src);
    const inline = (s) =>
      s
        .replace(/`([^`]+)`/g, '<code>$1</code>')
        .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
        .replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+|#[^\s)]+)\)/g, '<a href="$2" target="_blank" rel="noopener">$1</a>');
    const lines = src.split('\n');
    let html = '';
    let inList = false;
    let inCode = false;
    let codeBuf = [];
    const closeList = () => {
      if (inList) {
        html += '</ul>';
        inList = false;
      }
    };
    for (let line of lines) {
      if (/^```/.test(line.trim())) {
        closeList();
        if (!inCode) {
          inCode = true;
          codeBuf = [];
        } else {
          inCode = false;
          html += `<pre class="code-block">${codeBuf.join('\n')}</pre>`;
        }
        continue;
      }
      if (inCode) {
        codeBuf.push(line);
        continue;
      }
      if (/^###\s+/.test(line)) {
        closeList();
        html += `<h3>${inline(line.replace(/^###\s+/, ''))}</h3>`;
      } else if (/^##\s+/.test(line)) {
        closeList();
        html += `<h2>${inline(line.replace(/^##\s+/, ''))}</h2>`;
      } else if (/^#\s+/.test(line)) {
        closeList();
        html += `<h1>${inline(line.replace(/^#\s+/, ''))}</h1>`;
      } else if (/^\s*[-*]\s+/.test(line)) {
        if (!inList) {
          html += '<ul>';
          inList = true;
        }
        html += `<li>${inline(line.replace(/^\s*[-*]\s+/, ''))}</li>`;
      } else if (line.trim() === '') {
        closeList();
      } else {
        closeList();
        html += `<p>${inline(line)}</p>`;
      }
    }
    closeList();
    if (inCode) html += `<pre class="code-block">${codeBuf.join('\n')}</pre>`;
    return html;
  };

  // ---------------------------------------------------------------------------
  // Slider captcha widget
  // ---------------------------------------------------------------------------
  AL.mountCaptcha = function (mount, action, onToken) {
    mount.innerHTML = `<div class="captcha-box"><div class="cap-head"><span>安全验证 · 滑块</span><span class="cap-state">加载中…</span></div><div class="captcha-track"><div class="captcha-fill"></div><span class="cap-text">按住滑块，拖动到最右侧</span><div class="captcha-thumb" tabindex="0">${AL.icon('check', 16)}</div></div></div>`;
    const box = mount.querySelector('.captcha-box');
    const track = mount.querySelector('.captcha-track');
    const fill = mount.querySelector('.captcha-fill');
    const thumb = mount.querySelector('.captcha-thumb');
    const text = mount.querySelector('.cap-text');
    const stateEl = mount.querySelector('.cap-state');
    let challenge = null;
    let locked = false;
    let succeeded = false;
    let dragging = false;
    let startX = 0;
    let pointerY = 16;
    let target = 0;
    let current = 0;
    let raf = 0;
    let startTime = 0;
    let samples = [];
    let releaseRequested = false;

    const resetPos = () => {
      current = 0;
      target = 0;
      releaseRequested = false;
      samples = [];
      fill.style.width = '0px';
      thumb.style.transform = 'translateX(0px)';
    };

    async function init() {
      locked = false;
      succeeded = false;
      releaseRequested = false;
      box.classList.remove('done', 'failed');
      resetPos();
      stateEl.textContent = '加载中…';
      try {
        challenge = await AL.api('/api/v1/captcha/slider/challenge', { method: 'POST', body: { action } });
        stateEl.textContent = '请拖动滑块';
        thumb.style.opacity = '1';
      } catch (e) {
        stateEl.textContent = '验证加载失败，点击重试';
        challenge = null;
      }
    }

    const maxOffset = () => Math.max(10, track.getBoundingClientRect().width - 50);

    function paint() {
      const width = challenge ? challenge.width : 320;
      const ratio = Math.max(0, Math.min(1, current / width));
      const off = ratio * maxOffset();
      thumb.style.transform = `translateX(${off}px)`;
      fill.style.width = off + 16 + 'px';
    }

    function step() {
      if (!challenge) return;
      const width = challenge.width;
      const diff = target - current;
      current += diff * 0.26;
      if (Math.abs(target - current) < 0.35) current = target;
      const t = performance.now() - startTime;
      const rect = track.getBoundingClientRect();
      const jitter = Math.sin(t / 41) * 1.7 + Math.sin(t / 23 + 1) * 0.9;
      let y = pointerY;
      if (!dragging) y = 16 + Math.sin(t / 37) * 1.5;
      y = Math.max(2, Math.min(40, y + jitter));
      samples.push({ t, x: Math.max(0, Math.min(width, current)), y });
      paint();
      if (dragging || Math.abs(target - current) > 0.2) {
        raf = requestAnimationFrame(step);
      } else if (releaseRequested) {
        raf = 0;
        submit();
      } else {
        raf = 0;
      }
    }

    function submit() {
      if (!challenge || locked) return;
      locked = true;
      const width = challenge.width;
      const duration = samples.length ? samples[samples.length - 1].t - samples[0].t : 0;
      const payload = { nonce: challenge.nonce, action, samples, duration_ms: duration };
      stateEl.textContent = '验证中…';
      AL.api('/api/v1/captcha/slider/verify', { method: 'POST', body: payload })
        .then((res) => {
          succeeded = true;
          box.classList.add('done');
          stateEl.textContent = '验证通过';
          text.textContent = '验证通过';
          if (onToken) onToken(res.captcha_token);
        })
        .catch((e) => {
          const msg = e.message || '验证失败';
          stateEl.textContent = msg;
          box.classList.add('failed');
          setTimeout(() => {
            if (!succeeded) init();
          }, 900);
        });
    }

    thumb.addEventListener('pointerdown', (e) => {
      if (locked || !challenge) return;
      dragging = true;
      releaseRequested = false;
      startX = e.clientX;
      const rect = track.getBoundingClientRect();
      pointerY = e.clientY - rect.top;
      startTime = performance.now();
      samples = [{ t: 0, x: current, y: 16 + Math.sin(0) }];
      target = current;
      try { thumb.setPointerCapture(e.pointerId); } catch (_) {}
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(step);
    });
    thumb.addEventListener('pointermove', (e) => {
      if (!dragging || !challenge) return;
      const rect = track.getBoundingClientRect();
      pointerY = e.clientY - rect.top;
      const usable = Math.max(10, rect.width - 50);
      const dx = ((e.clientX - startX) / usable) * challenge.width;
      target = Math.max(0, Math.min(challenge.width, current + 0));
      target = Math.max(0, Math.min(challenge.width, dx));
    });
    const endDrag = (e) => {
      if (!dragging || !challenge) return;
      dragging = false;
      const width = challenge.width;
      if (target >= width * 0.94) {
        target = width;
        releaseRequested = true;
        if (!raf) raf = requestAnimationFrame(step);
      } else {
        target = 0;
        releaseRequested = false;
        stateEl.textContent = '请拖动到最右侧';
        box.classList.add('failed');
        setTimeout(() => box.classList.remove('failed'), 500);
        cancelAnimationFrame(raf);
        raf = requestAnimationFrame(step);
      }
    };
    thumb.addEventListener('pointerup', endDrag);
    thumb.addEventListener('pointercancel', endDrag);
    init();
    return { reset: init };
  };

  AL.query = function (name) {
    const params = new URLSearchParams((location.hash.split('?')[1] || '') + '&' + (location.search.split('?')[1] || ''));
    return params.get(name);
  };

  AL.theme.init();
})();
