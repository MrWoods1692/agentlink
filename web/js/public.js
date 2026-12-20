(function () {
  const AL = (window.AL = window.AL || {});

  AL.loadSite = async function (force) {
    if (!force && AL.state.site) return AL.state.site;
    const site = await AL.api('/api/v1/public/site-config');
    AL.state.site = site;
    document.title = site.seo_title || site.site_name || 'AgentLink';
    const setMeta = (name, content) => {
      if (!content) return;
      let m = document.querySelector(`meta[name="${name}"]`);
      if (!m) {
        m = document.createElement('meta');
        m.setAttribute('name', name);
        document.head.appendChild(m);
      }
      m.setAttribute('content', content);
    };
    setMeta('description', site.seo_description || '');
    setMeta('keywords', site.seo_keywords || '');
    return site;
  };

  AL.loadPage = async function (slug, force) {
    if (!force && AL.state.pageCache[slug]) return AL.state.pageCache[slug];
    const data = await AL.api('/api/v1/public/pages/' + encodeURIComponent(slug));
    AL.state.pageCache[slug] = data;
    return data;
  };

  AL.refreshMe = async function () {
    try {
      const data = await AL.api('/api/v1/auth/me');
      AL.state.me = data.user;
      AL.state.csrf = data.csrf_token;
      AL.state.unread = data.unread_important_announcements || 0;
      AL.state.adminContact = data.admin_contact_email;
      return data.user;
    } catch (e) {
      if (e.code === 'ACCOUNT_BANNED') {
        AL.state.me = null;
        return null;
      }
      AL.state.me = null;
      return null;
    }
  };

  AL.header = function (active) {
    const site = AL.state.site || {};
    const name = AL.esc(site.site_name || 'AgentLink');
    const me = AL.state.me;
    const links = [
      ['', '首页'],
      ['relay', '中继网络'],
      ['download', '下载 CLI'],
      ['docs', '使用文档'],
    ];
    return `<header class="site-header"><div class="container header-inner">
      <a class="brand" href="#/">${AL.brandMark()}<span>${name}</span></a>
      <nav class="nav-links" id="nav-links">${links.map(([h, l]) => `<a href="#/${h}" class="${active === h ? 'active' : ''}">${l}</a>`).join('')}
                <details class="nav-dropdown"><summary>更多 ${AL.icon('chevron', 12)}</summary><div><a class="${active === 'about' ? 'active' : ''}" href="#/about">关于 AgentLink</a><a href="#/relay" data-scroll="leaderboard">贡献排行榜</a></div></details>
      </nav>
      <div class="header-actions">
        ${AL.theme.buttonHtml()}
        ${me ? `<a class="btn btn-sm btn-primary" href="#/console">进入控制台</a>` : `<a class="btn btn-sm btn-ghost hide-sm" href="#/login">登录</a><a class="btn btn-sm btn-primary" href="#/register">免费开始</a>`}
        <button class="btn btn-icon btn-ghost mobile-menu-btn" id="mobile-menu-btn" aria-label="打开导航菜单" aria-controls="nav-links">${AL.icon('menu', 18)}</button>
      </div>
    </div></header>`;
  };

  AL.footer = function (footerCfg) {
    const site = AL.state.site || {};
    const f = footerCfg || {};
    const links = f.links || [
      { label: '下载 CLI', href: '#/download' },
      { label: '使用文档', href: '#/docs' },
      { label: '中继网络', href: '#/relay' },
      { label: '用户协议', href: '#/legal/terms' },
      { label: '隐私政策', href: '#/legal/privacy' },
      { label: '使用规范', href: '#/legal/rules' },
      { label: '关于 AgentLink', href: '#/about' },
    ];
    return `<footer class="site-footer"><div class="container footer-inner">
      <div style="max-width:340px">
        <div class="brand" style="margin-bottom:10px">${AL.brandMark()}<span>${AL.esc(site.site_name || 'AgentLink')}</span></div>
        <p class="muted" style="font-size:12.5px;margin:0 0 8px">${AL.esc(f.description || site.site_tagline || '')}</p>
        ${site.admin_contact_email ? `<p class="muted" style="font-size:12px;margin:0">联系管理员：<span class="mono">${AL.esc(site.admin_contact_email)}</span></p>` : ''}
      </div>
      <div class="footer-links">${links.map((l) => `<a href="${AL.esc(l.href)}">${AL.esc(l.label)}</a>`).join('')}</div>
    </div><div class="container footer-bottom">${AL.esc(f.copyright || '© 2026 AgentLink. All rights reserved.')} · v${AL.esc(site.app_version || '1.0.0')}</div></footer>`;
  };

  AL.bindCommon = function (root) {
    root.querySelectorAll('[data-theme-toggle]').forEach((b) => b.addEventListener('click', () => AL.theme.toggle()));
    const menu = root.querySelector('#mobile-menu-btn');
    const nav = root.querySelector('#nav-links');
    if (menu && nav) {
      menu.setAttribute('aria-expanded', 'false');
      menu.addEventListener('click', () => { const open = nav.classList.toggle('open'); menu.setAttribute('aria-expanded', String(open)); });
      nav.querySelectorAll('a').forEach((a) => a.addEventListener('click', () => { nav.classList.remove('open'); menu.setAttribute('aria-expanded', 'false'); }));
      nav.querySelectorAll('details').forEach((d) => d.addEventListener('toggle', () => { if (d.open) nav.querySelectorAll('details').forEach((other) => { if (other !== d) other.open = false; }); }));
    }
    root.querySelectorAll('[data-copy]').forEach((b) =>
      b.addEventListener('click', () => AL.copy(b.dataset.copy, b.dataset.copyMsg || '已复制'))
    );
    root.querySelectorAll('.faq-q').forEach((b) =>
      b.addEventListener('click', () => {
        const open = b.closest('.faq-item').classList.toggle('open');
        b.setAttribute('aria-expanded', String(open));
      })
    );
    AL.enhanceSelects(root);
  };

  AL.clearTimers = function () {
    (AL._timers || []).forEach((t) => clearInterval(t));
    AL._timers = [];
  };
  AL.addTimer = function (t) {
    AL._timers = AL._timers || [];
    AL._timers.push(t);
  };

  AL.routeSvg = function () {
    const lanes = [
      { y: 34, color: '#F2EFE6', label: 'LAN' },
      { y: 74, color: '#FF4B3E', label: 'P2P' },
      { y: 114, color: '#8B877D', label: 'PUBLIC' },
      { y: 154, color: '#D8A23A', label: 'RELAY' },
    ];
    return `<svg class="route-svg" viewBox="0 0 520 200" xmlns="http://www.w3.org/2000/svg" role="img" aria-label="四级智能路由示意">
      <line x1="20" y1="24" x2="500" y2="24" stroke="#F2EFE6" stroke-opacity=".14" stroke-width="1"/>
      <line x1="20" y1="176" x2="500" y2="176" stroke="#F2EFE6" stroke-opacity=".14" stroke-width="1"/>
      <text x="24" y="18" fill="#F2EFE6" fill-opacity=".45" font-size="8" font-family="ui-monospace, monospace" letter-spacing="1">ROUTE PROBE / 04 LANES</text>
      <rect x="34" y="76" width="52" height="48" fill="#111110" stroke="#F2EFE6" stroke-width="1.4"/>
      <text x="60" y="97" text-anchor="middle" font-size="9" fill="#F2EFE6" font-family="ui-monospace, monospace" font-weight="700">AGENT</text>
      <text x="60" y="110" text-anchor="middle" font-size="7.5" fill="#8B877D" font-family="ui-monospace, monospace">caller</text>
      <rect x="434" y="76" width="52" height="48" fill="#FF4B3E"/>
      <text x="460" y="97" text-anchor="middle" font-size="9" fill="#fff" font-family="ui-monospace, monospace" font-weight="700">HOST</text>
      <text x="460" y="110" text-anchor="middle" font-size="7.5" fill="#fff" fill-opacity=".8" font-family="ui-monospace, monospace">shell</text>
      ${lanes
        .map(
          (l, i) => `<g class="lane" data-lane="${i}">
            <path d="M86 100 C 150 ${100 + (l.y - 100) * 1.1}, 200 ${l.y}, 260 ${l.y} S 370 ${100 + (l.y - 100) * 1.1}, 434 100" fill="none" stroke="${l.color}" stroke-width="1.2" opacity=".3"/>
            <path class="lane-flow flow-dash" d="M86 100 C 150 ${100 + (l.y - 100) * 1.1}, 200 ${l.y}, 260 ${l.y} S 370 ${100 + (l.y - 100) * 1.1}, 434 100" fill="none" stroke="${l.color}" stroke-width="2" stroke-linecap="butt"/>
            <text x="260" y="${l.y - 6}" text-anchor="middle" font-size="8" fill="${l.color}" font-family="ui-monospace, monospace" letter-spacing=".5">${String(i + 1).padStart(2, '0')} · ${l.label}</text>
          </g>`
        )
        .join('')}
      <rect x="254" y="94" width="12" height="12" fill="#F2EFE6"/>
      <rect x="257" y="97" width="6" height="6" fill="#FF4B3E"/>
    </svg>`;
  };

  AL.startHeroAnimation = function (root) {
    const pills = root.querySelectorAll('.route-pill');
    const lanes = root.querySelectorAll('.lane');
    const term = root.querySelector('#hero-terminal');
    const lines = [
      '<span class="tl-dim">$</span> <span class="tl-cmd">agentlink exec --target al_live_•••• --cmd "uname -a"</span>',
      '<span class="tl-dim">→</span> 探测链路: LAN 不可达 · P2P 失败 → 公网直连 → <span class="tl-ok">中继转发 (上海 · 23ms)</span>',
      '<span class="tl-ok">✓</span> Linux build-node 6.8.0 x86_64 · exit_code=0 · 142ms',
    ];
    let li = 0;
    if (term) {
      term.innerHTML = '<span class="tl-dim">$</span> <span class="cursor-blink"></span>';
      const t = setInterval(() => {
        li = (li + 1) % (lines.length + 2);
        term.innerHTML = lines.slice(0, li).map((l) => `<div>${l}</div>`).join('') + (li < lines.length ? '<span class="cursor-blink"></span>' : '');
      }, 1500);
      AL.addTimer(t);
    }
    if (pills.length) {
      let idx = 0;
      const setActive = () => {
        pills.forEach((p, i) => p.classList.toggle('active', i === idx));
        lanes.forEach((l, i) => l.querySelectorAll('path').forEach((path) => path.setAttribute('opacity', i === idx ? '1' : '.22')));
      };
      setActive();
      const t = setInterval(() => {
        idx = (idx + 1) % pills.length;
        setActive();
      }, 2100);
      AL.addTimer(t);
    }
  };

  AL.enhanceHome = function (root) {
    const reduce = !!(window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches);

    // Reveal sections and cards as they scroll into view.
    const revealEls = root.querySelectorAll('[data-reveal]');
    if (!reduce && 'IntersectionObserver' in window) {
      revealEls.forEach((el) => el.classList.add('lp-reveal'));
      const io = new IntersectionObserver((entries) => {
        entries.forEach((en) => {
          if (en.isIntersecting) { en.target.classList.add('lp-in'); io.unobserve(en.target); }
        });
      }, { rootMargin: '0px 0px -6% 0px', threshold: 0.06 });
      revealEls.forEach((el) => io.observe(el));
      AL.registerCleanup(() => io.disconnect());
    }

    // Count-up statistics using the API numbers attached to each cell.
    const fmt = [
      (n) => AL.fmtNum(Math.round(n)) + '<span class="unit">人</span>',
      (n) => AL.fmtNum(Math.round(n)) + '<span class="unit">台</span>',
      (n) => AL.fmtNum(Math.round(n)) + '<span class="unit">个</span>',
      (n) => Number(n).toFixed(1) + '<span class="unit">Mbps</span>',
    ];
    let raf = 0;
    root.querySelectorAll('.lp-count').forEach((el) => {
      const target = Number(el.dataset.count || 0);
      const format = fmt[Number(el.dataset.fmt || 0)];
      if (reduce || !format || target <= 0 || !('IntersectionObserver' in window)) return;
      let started = false;
      const run = () => {
        if (started) return;
        started = true;
        const t0 = performance.now(), dur = 1100;
        const step = (now) => {
          const p = Math.min(1, (now - t0) / dur);
          const eased = 1 - Math.pow(1 - p, 3);
          el.innerHTML = format(target * eased);
          if (p < 1) raf = requestAnimationFrame(step);
        };
        raf = requestAnimationFrame(step);
      };
      const co = new IntersectionObserver((ents) => ents.forEach((en) => {
        if (en.isIntersecting) { run(); co.disconnect(); }
      }), { threshold: 0.35 });
      co.observe(el);
      AL.registerCleanup(() => co.disconnect());
    });
    AL.registerCleanup(() => { if (raf) cancelAnimationFrame(raf); });

    const finePointer = !!(window.matchMedia && window.matchMedia('(hover: hover) and (pointer: fine)').matches);
    if (reduce || !finePointer) return;

    // Pointer-follow spotlight + gentle 3D tilt on the hero visual.
    const hero = root.querySelector('.lp-hero');
    const card = root.querySelector('.lp-visual-card');
    if (hero && card) {
      const onMove = (e) => {
        const r = hero.getBoundingClientRect();
        hero.style.setProperty('--mx', (((e.clientX - r.left) / r.width) * 100).toFixed(2) + '%');
        hero.style.setProperty('--my', (((e.clientY - r.top) / r.height) * 100).toFixed(2) + '%');
        const cr = card.getBoundingClientRect();
        const dx = (e.clientX - (cr.left + cr.width / 2)) / cr.width;
        const dy = (e.clientY - (cr.top + cr.height / 2)) / cr.height;
        card.style.transform = `perspective(1200px) rotateX(${(-dy * 4).toFixed(2)}deg) rotateY(${(dx * 5).toFixed(2)}deg)`;
      };
      const onLeave = () => { card.style.transform = ''; };
      hero.addEventListener('mousemove', onMove);
      hero.addEventListener('mouseleave', onLeave);
      AL.registerCleanup(() => { hero.removeEventListener('mousemove', onMove); hero.removeEventListener('mouseleave', onLeave); });
    }

    // Hover spotlight on cards.
    root.querySelectorAll('.lp-bento-card, .lp-quick-card, .lp-routing-card').forEach((c) => {
      c.addEventListener('pointermove', (e) => {
        const r = c.getBoundingClientRect();
        c.style.setProperty('--cx', (((e.clientX - r.left) / r.width) * 100).toFixed(1) + '%');
        c.style.setProperty('--cy', (((e.clientY - r.top) / r.height) * 100).toFixed(1) + '%');
      });
    });
  };

  AL.renderHome = async function (root) {
    let site, page, anns, stats;
    try {
      [site, page, anns, stats] = await Promise.all([
        AL.loadSite(),
        AL.loadPage('home'),
        AL.api('/api/v1/public/announcements'),
        AL.api('/api/v1/public/stats'),
      ]);
    } catch (e) {
      root.innerHTML = `<div class="empty-state" style="margin:80px auto;max-width:520px"><h3>页面加载失败</h3><p>${AL.esc(e.message)}</p><button class="btn btn-primary" onclick="location.reload()">重新加载</button></div>`;
      return;
    }
    const hero = page.sections.hero || {};
    const bento = page.sections.bento || {};
    const routing = page.sections.routing || {};
    const pricing = page.sections.pricing || {};
    const faq = page.sections.faq || {};
    const footer = page.sections.footer || {};
    const banner = (anns.announcements || []).find((a) => (a.placements || []).includes('banner'));
    const accents = { cyan: 'var(--accent)', indigo: 'var(--text)', emerald: 'var(--ok)', amber: 'var(--warn)', sky: 'var(--info)', rose: 'var(--accent)' };
    const iconMap = { rust: 'cpu', terminal: 'terminal', lock: 'lock', log: 'file', monitor: 'activity', globe: 'globe' };
    const title = hero.title || '让 AI Agent 安全触达每一台电脑';
    const parts = title.split('，');
    const titleHtml = parts.length > 1 ? `${AL.esc(parts[0])}，<span class="grad">${AL.esc(parts.slice(1).join('，'))}</span>` : `<span class="grad">${AL.esc(title)}</span>`;
    const statDefs = hero.stats || ['全站注册用户', '在线设备', '社区中继节点', '中继实时带宽'];
    const statRaw = [Number(stats.total_users || 0), Number(stats.online_devices || 0), Number(stats.community_relays || 0), Number(stats.relay_bandwidth_mbps || 0)];
    const statFmt = [
      (n) => AL.fmtNum(Math.round(n)) + '<span class="unit">人</span>',
      (n) => AL.fmtNum(Math.round(n)) + '<span class="unit">台</span>',
      (n) => AL.fmtNum(Math.round(n)) + '<span class="unit">个</span>',
      (n) => Number(n).toFixed(1) + '<span class="unit">Mbps</span>',
    ];
    const statVals = statFmt.map((f, i) => f(statRaw[i]));

    const particles = [[6,22,10,-1],[14,68,13,-4],[22,36,11,-2],[31,78,14,-6],[39,14,12,-3],[47,58,10,-1],[55,28,13,-5],[62,72,11,-2],[70,18,14,-4],[78,62,12,-1],[85,34,10,-3],[92,76,13,-5],[9,86,12,-2],[58,90,11,-4]];
    const particleHtml = particles.map(([x, y, d, dl]) => `<i style="--x:${x}%;--y:${y}%;--d:${d}s;--delay:${dl}s"></i>`).join('');
    const marqueeItems = [['terminal', 'CLI 远程执行'], ['layers', 'MCP 工具接入'], ['shield', '访问控制 ACL'], ['lock', '端到端加密'], ['globe', '分布式中继'], ['activity', '实时设备遥测'], ['sparkles', 'Agent Skill'], ['file', '使用文档'], ['download', 'Windows · macOS · Linux']];
    const marqueeGroup = `<div class="lp-marquee-group">${marqueeItems.map(([ic, label]) => `<span class="lp-marquee-item">${AL.icon(ic, 15)}${label}</span><i class="lp-marquee-dot"></i>`).join('')}</div>`;
    root.innerHTML = `
      ${banner ? `<div class="ann-banner"><span class="ann-tag">公告</span><a href="#/console/announcements" style="color:inherit">${AL.esc(banner.title)}</a><button class="ann-close" onclick="this.parentElement.remove()" aria-label="关闭公告">×</button></div>` : ''}
      ${AL.header('')}
      <main class="landing">
        <section class="hero lp-hero">
          <div class="lp-hero-aurora" aria-hidden="true"></div>
          <div class="lp-hero-gridlines" aria-hidden="true"></div>
          <div class="lp-hero-particles" aria-hidden="true">${particleHtml}</div>
          <div class="lp-hero-orborbit" aria-hidden="true"></div>
          <div class="container hero-grid">
            <div class="lp-hero-copy">
              <div class="hero-badge"><span class="pulse-dot"></span>${AL.esc(hero.badge || 'v1.0 · 全部功能免费 · 不限设备数量')}</div>
              <h1>${titleHtml}</h1>
              <p class="lead">${AL.esc(hero.subtitle || '')}</p>
              <div class="hero-cta">
                <a class="btn btn-primary btn-lg" href="#/register">${AL.esc(hero.primary_cta || '开始免费使用')} ${AL.icon('chevron', 16)}</a>
                <a class="btn lp-btn-secondary btn-lg" href="#/docs">${AL.icon('file', 16)} 阅读使用文档</a>
              </div>
              <div class="lp-hero-links">
                <a href="#/download">${AL.icon('download', 14)} 下载客户端</a>
                <a href="#/docs/mcp">${AL.icon('layers', 14)} 接入 MCP</a>
                <a href="/assets/agentlink-skill.md" download="agentlink-skill.md">${AL.icon('sparkles', 14)} 获取 Agent Skill</a>
                <a href="#/docs/api">${AL.icon('terminal', 14)} 调用 API</a>
              </div>
              <div class="stat-strip">
                ${statDefs.map((l, i) => `<div class="stat-cell"><div class="val lp-count" data-count="${statRaw[i] ?? 0}" data-fmt="${i}">${statVals[i] || '—'}</div><div class="lbl">${AL.esc(l)}</div></div>`).join('')}
              </div>
            </div>
            <div class="hero-visual">
              <div class="visual-card lp-visual-card">
                <div class="visual-head"><span class="lp-visual-title"><i class="lp-live-dot"></i>agentlink <span class="lp-visual-sep">/</span> route probe</span><span class="win-dots" aria-hidden="true"><i></i><i></i><i></i></span></div>
                <div class="route-demo">${AL.routeSvg()}</div>
                <div class="route-legend">
                  ${(routing.steps || []).map((s) => `<div class="route-pill"><span class="pl-name">${AL.esc(s.title)}</span><span class="pl-lat">${AL.esc(s.latency)}</span></div>`).join('')}
                </div>
                <div class="terminal-line lp-terminal" id="hero-terminal" style="min-height:92px"></div>
              </div>
              <div class="lp-float-note lp-float-note-a"><span class="lp-float-icon">${AL.icon('shield', 16)}</span><div><strong>端到端加密</strong><small>中继只转发密文</small></div></div>
              <div class="lp-float-note lp-float-note-b"><span class="lp-float-icon lp-float-ok">${AL.icon('zap', 16)}</span><div><strong>一条命令即可调用</strong><small>CLI · MCP · HTTP API</small></div></div>
            </div>
          </div>
        </section>

        <section class="lp-marquee" aria-hidden="true"><div class="lp-marquee-track">${marqueeGroup}${marqueeGroup}</div></section>

        <section class="section lp-section lp-features" id="features"><div class="container">
          <div class="section-head lp-section-head" data-reveal><div class="eyebrow">CORE CAPABILITIES</div><h2>${AL.esc(bento.title || '')}</h2><p>${AL.esc(bento.subtitle || '')}</p></div>
          <div class="bento">
            ${(bento.items || []).map((it, i) => `<div class="bento-card lp-bento-card" data-reveal style="--ac:${accents[it.accent] || 'var(--accent)'};--rd:${i * 70}ms">
              <div class="bento-icon">${AL.icon(iconMap[it.icon] || 'sparkles', 20)}</div>
              <h3>${AL.esc(it.title)}</h3><p>${AL.esc(it.desc)}</p>
              <span class="bento-tag">${['zero-config', 'full-shell', 'ed25519 + x25519', 'local-first', '2s live', 'e2ee relay'][i] || 'agentlink'}</span>
            </div>`).join('')}
          </div>
        </div></section>

        <section class="section lp-section lp-quickstart" id="start"><div class="container">
          <div class="section-head lp-section-head" data-reveal><div class="eyebrow">QUICK START</div><h2>三步，让 AI 连接到你的设备</h2><p>从下载客户端到在 AI 助手中调用远程设备，只需要几分钟。</p></div>
          <div class="lp-quick-grid">
            <a class="lp-quick-card" href="#/docs/quickstart" data-reveal style="--rd:0ms"><span class="lp-quick-no">01</span><span class="lp-quick-icon">${AL.icon('download', 20)}</span><h3>下载并绑定设备</h3><p>选择对应系统的客户端，运行安装向导完成绑定与开机自启。</p><span class="lp-quick-more">查看安装指南 ${AL.icon('chevron', 14)}</span></a>
            <a class="lp-quick-card" href="#/docs/mcp" data-reveal style="--rd:90ms"><span class="lp-quick-no">02</span><span class="lp-quick-icon">${AL.icon('layers', 20)}</span><h3>接入 MCP 或 API</h3><p>用 MCP 配置把远程设备变成工具，或在代码里调用 HTTP API。</p><span class="lp-quick-more">查看 MCP 文档 ${AL.icon('chevron', 14)}</span></a>
            <a class="lp-quick-card" href="#/docs/skill" data-reveal style="--rd:180ms"><span class="lp-quick-no">03</span><span class="lp-quick-icon">${AL.icon('sparkles', 20)}</span><h3>安装 Agent Skill</h3><p>下载 SKILL.md，让 AI 助手遵循统一的安全与执行准则。</p><span class="lp-quick-more">下载 Skill ${AL.icon('chevron', 14)}</span></a>
          </div>
        </div></section>

        <section class="section lp-section lp-routing" id="routing"><div class="container">
          <div class="section-head lp-section-head" data-reveal><div class="eyebrow">SMART ROUTING</div><h2>${AL.esc(routing.title || '')}</h2><p>${AL.esc(routing.subtitle || '')}</p></div>
          <div class="routing-steps lp-routing-steps">
            ${(routing.steps || []).map((s, i) => `<div class="routing-card lp-routing-card" data-route-card="${i}" data-reveal style="--rd:${i * 70}ms">
              <div class="lp-route-head"><div class="step-no">STEP 0${i + 1}</div><span class="rc-lat">${AL.icon('clock', 12)} ${AL.esc(s.latency)}</span></div><h3>${AL.esc(s.title)}</h3><p>${AL.esc(s.desc)}</p>
            </div>`).join('')}
          </div>
        </div></section>

        <section class="section lp-section lp-relay" id="relay"><div class="container">
          <div class="section-head lp-section-head" data-reveal><div class="eyebrow">COMMUNITY RELAY NETWORK</div><h2>分布式中继网络 · 全球节点地图</h2><p>公网节点自愿贡献闲置带宽，中继零知识转发密文；贡献值排行榜实时激励。</p></div>
          <div class="lp-map-panel" id="home-relay-map" data-reveal></div>
          <div class="relay-bottom-grid lp-relay-grid">
            <div class="card lp-panel" data-reveal style="--rd:60ms"><div class="section-title">贡献值排行榜</div><div id="home-leaderboard"></div></div>
            <div class="card lp-panel" data-reveal style="--rd:140ms">
              <div class="section-title">成为社区中继节点</div>
              <div class="row gap-12 mb-16" style="align-items:flex-start"><div class="bento-icon" style="--ac:var(--text);margin:0">${AL.icon('router', 20)}</div><div><div style="font-weight:600">把闲置公网带宽变成社区基础设施</div><div class="muted" style="font-size:12.5px">在本地面板或 CLI 中一键开启，随时可限速或关闭。</div></div></div>
              <ol class="soft" style="font-size:13px;padding-left:18px;margin:0 0 16px;line-height:1.9">
                <li>运行 <span class="mono">agentlink setup</span>，向导自动检测 NAT 与公网可达性</li>
                <li>显式勾选同意贡献，可选自定义节点名称与带宽上限</li>
                <li>节点出现在全球地图与排行榜，可随时 <span class="mono">agentlink relay disable</span></li>
              </ol>
              <div class="code-block mb-12"><span class="code-prompt">$</span> agentlink relay enable<br><span class="code-prompt">$</span> agentlink relay limit 10mbps</div>
              <div class="row gap-8"><a class="btn btn-primary btn-sm" href="#/download">下载 CLI</a><a class="btn btn-sm" href="#/relay">查看中继网络</a></div>
            </div>
          </div>
        </div></section>

        <section class="section lp-section lp-pricing" id="pricing"><div class="container">
          <div class="lp-pricing-grid">
            <div class="lp-pricing-main">
              <div class="section-head lp-section-head" data-reveal><div class="eyebrow">PRICING</div><h2>${AL.esc(pricing.title || '简单透明的定价')}</h2><p>${AL.esc(pricing.subtitle || '')}</p></div>
              <div class="pricing-card lp-price-card" data-reveal>
                <div class="pricing-top">
                  <div><div class="lp-plan-name">AgentLink · 全功能版</div><div class="price-big">${AL.esc(pricing.price || '¥0')}</div></div>
                  <div class="price-note">${AL.esc(pricing.price_note || '全部功能免费 · 不限设备数量')}</div>
                </div>
                <ul class="feature-list">${(pricing.features || []).map((f) => `<li>${AL.icon('check', 15)}<span>${AL.esc(f)}</span></li>`).join('')}</ul>
                <div class="lp-price-foot">
                  <div class="muted" style="font-size:12.5px">没有试用期、没有隐藏用量限制、无需绑定支付方式。</div>
                  <a class="btn btn-primary btn-lg" href="#/register">${AL.esc(pricing.cta || '立即免费开始')} ${AL.icon('chevron', 16)}</a>
                </div>
              </div>
            </div>
            <div class="lp-faq-col">
              <div class="section-head lp-section-head" data-reveal><div class="eyebrow">FAQ</div><h2>${AL.esc(faq.title || '常见问题')}</h2></div>
              <div class="faq-list">${(faq.items || []).map((f, i) => `<div class="faq-item lp-faq-item" data-reveal style="--rd:${i * 50}ms"><button class="faq-q" aria-expanded="false"><span>${AL.esc(f.q)}</span><span class="plus">${AL.icon('plus', 16)}</span></button><div class="faq-a">${AL.esc(f.a)}</div></div>`).join('')}</div>
            </div>
          </div>
        </div></section>

        <section class="container lp-cta-wrap"><div class="lp-cta-band" data-reveal>
          <div><h2>准备好把设备交给 AI 了吗？</h2><p>免费创建账号，下载客户端，几分钟内完成第一次远程调用。</p></div>
          <div class="row gap-12 wrap"><a class="btn btn-primary btn-lg" href="#/register">${AL.icon('zap', 16)} 免费开始</a><a class="btn lp-btn-secondary btn-lg" href="#/docs/quickstart">阅读使用文档</a></div>
        </div></section>
      </main>
      ${AL.footer(footer)}`;

    AL.bindCommon(root);
    AL.startHeroAnimation(root);
    AL.enhanceHome(root);

    // Route cards cycling highlight
    const routeCards = root.querySelectorAll('[data-route-card]');
    if (routeCards.length) {
      let i = 0;
      const t = setInterval(() => {
        routeCards.forEach((c, j) => c.classList.toggle('active', j === i));
        i = (i + 1) % routeCards.length;
      }, 1900);
      AL.addTimer(t);
    }
    AL.renderRelayMap(root.querySelector('#home-relay-map'), { compact: true });
    AL.renderLeaderboard(root.querySelector('#home-leaderboard'));
    const rg = root.querySelector('.relay-bottom-grid');
    if (rg && window.innerWidth <= 1024) rg.style.gridTemplateColumns = '1fr';
  };

  AL.renderRelayPage = async function (root) {
    let page, anns;
    try {
      [page] = await Promise.all([AL.loadPage('relay')]);
    } catch (e) {
      root.innerHTML = `<div class="empty-state" style="margin:80px auto;max-width:520px"><p>${AL.esc(e.message)}</p></div>`;
      return;
    }
    const intro = page.sections.intro || {};
    root.innerHTML = `
      ${AL.header('relay')}
      <main>
        <section class="hero" style="padding-bottom:24px"><div class="container" style="position:relative;z-index:1;max-width:900px;text-align:center">
          <div class="hero-badge" style="margin:0 auto 18px"><span class="pulse-dot"></span>OPEN RELAY NETWORK · 零知识密文转发</div>
          <h1 style="font-size:clamp(30px,4vw,44px)">${AL.esc(intro.title || '社区中继网络')}</h1>
          <p class="lead" style="margin:0 auto 26px;max-width:680px">${AL.esc(intro.subtitle || '')}</p>
          <div class="row" style="justify-content:center;gap:10px;flex-wrap:wrap">
            <a class="btn btn-primary" href="#/download">${AL.icon('download', 15)} 下载 CLI 贡献节点</a>
            <button class="btn" id="relay-refresh-btn">${AL.icon('refresh', 15)} 刷新地图数据</button>
          </div>
        </div></section>
        <section class="section" style="padding-top:8px"><div class="container">
          <div id="relay-page-map"></div>
          <div style="display:grid;grid-template-columns:1.2fr .8fr;gap:20px;margin-top:20px" class="relay-bottom-grid">
            <div class="card"><div id="relay-page-leaderboard"></div></div>
            <div class="card">
              <div class="section-title">节点运行要求</div>
              <ul class="soft" style="font-size:13px;padding-left:18px;line-height:1.95;margin:0 0 16px">
                <li>具备公网 IPv4/IPv6，或通过 NAT 端口转发 / DDNS 映射到本机中继端口</li>
                <li>安装 AgentLink CLI 并在向导或本地面板中显式开启中继贡献</li>
                <li>可设置贡献带宽上限</li>
              </ul>
              <a class="btn btn-primary btn-block" href="#/download">${AL.icon('download', 15)} 下载并开启中继贡献</a>
            </div>
          </div>
        </div></section>
      </main>
      ${AL.footer()}`;
    AL.bindCommon(root);
    const mapCtl = await AL.renderRelayMap(root.querySelector('#relay-page-map'));
    await AL.renderLeaderboard(root.querySelector('#relay-page-leaderboard'));
    const btn = root.querySelector('#relay-refresh-btn');
    if (btn) {
      btn.addEventListener('click', async () => {
        if (mapCtl) await mapCtl.refresh(true);
        AL.toast('中继网络数据已刷新');
      });
    }
    const rg = root.querySelector('.relay-bottom-grid');
    if (rg && window.innerWidth <= 1024) rg.style.gridTemplateColumns = '1fr';
  };

  AL.renderDownload = async function (root) {
    let site, page;
    try {
      [site, page] = await Promise.all([AL.loadSite(), AL.loadPage('download')]);
    } catch (e) {
      root.innerHTML = `<div class="empty-state" style="margin:80px auto;max-width:520px"><p>${AL.esc(e.message)}</p></div>`;
      return;
    }
    const d = page.sections.download || {};
    const links = site.download_links || {};
    const mirrors = Array.isArray(links.mirrors) ? links.mirrors.filter((m) => m && m.url) : [];
    const platforms = [
      ['windows_x64', 'Windows x64', 'windows', links.windows_installer_x64 || links.windows_x64, links.windows_x64, '可视化安装向导 · 安装中配置 Key'],
      ['windows_arm64', 'Windows arm64', 'windows', links.windows_installer_arm64 || links.windows_arm64, links.windows_arm64, '可视化安装向导 · 安装中配置 Key'],
      ['macos_arm64', 'macOS Apple Silicon', 'apple', links.macos_arm64, '', '单二进制'],
      ['macos_intel', 'macOS Intel', 'apple', links.macos_intel, '', '单二进制'],
      ['linux_x64', 'Linux x86_64', 'linux', links.linux_x64, '', '单二进制'],
      ['linux_arm64', 'Linux aarch64', 'linux', links.linux_arm64, '', '单二进制'],
    ];
    root.innerHTML = `
      ${AL.header('download')}
      <main>
        <section class="hero" style="padding-bottom:36px"><div class="container" style="position:relative;z-index:1;max-width:880px;text-align:center">
          <div class="hero-badge" style="margin:0 auto 16px"><span class="pulse-dot"></span>RUST · SINGLE BINARY · ${AL.esc(links.version || 'v1.0.0')}</div>
          <h1 style="font-size:clamp(30px,4vw,44px)">${AL.esc(d.title || '下载 AgentLink CLI')}</h1>
          <p class="lead" style="margin:0 auto;max-width:620px">${AL.esc(d.subtitle || '')}</p>
        </div></section>
        <section class="section" style="padding-top:0"><div class="container">
          <div class="alert alert-info mb-16" style="font-size:13px">Windows 用户请下载「下载安装器」按钮对应的 <span class="mono">AgentLink-Setup-*.exe</span>：它会弹出图形安装窗口，并在安装过程中填写 Device Key 完成绑定。直接双击「仅命令行 EXE」不会弹出安装窗口，属于正常现象。</div>
          <div class="device-grid" style="grid-template-columns:repeat(3,1fr)">
            ${platforms.map((p) => `<div class="device-card">
              <div class="row gap-12 mb-12"><div class="bento-icon" style="margin:0">${AL.icon(p[2], 20)}</div><div><div style="font-weight:600">${p[1]}</div><div class="muted" style="font-size:11.5px">${AL.esc(p[5] || '单二进制')} · 内置本地管理面板</div></div></div>
              <a class="btn ${p[3] ? 'btn-primary' : ''} btn-block btn-sm" href="${AL.esc(p[3] || '#')}" ${p[3] ? 'target="_blank" rel="noopener"' : 'style="opacity:.5;pointer-events:none"'}>${AL.icon('download', 14)} ${p[3] ? (p[4] ? '下载安装器（推荐）' : '下载') : '链接待配置'}</a>
              ${p[4] ? `<a class="btn btn-ghost btn-block btn-sm mt-8" href="${AL.esc(p[4])}" target="_blank" rel="noopener" style="font-size:12px">仅命令行 EXE（高级 · 无安装窗口）</a>` : ''}
            </div>`).join('')}
          </div>
          ${mirrors.length ? `<div class="card mt-20" id="mirror-links">
            <div class="row between mb-12"><div class="section-title" style="margin:0">网盘 / 备用下载线路</div><span class="badge badge-gray">${mirrors.length} 条</span></div>
            <div class="mirror-grid">
              ${mirrors.map((m) => `<div class="mirror-item"><div><div style="font-weight:600">${AL.esc(m.label || '备用下载')}</div><div class="muted" style="font-size:12px">${AL.esc(m.note || '')}</div></div><a class="btn btn-sm" href="${AL.esc(m.url)}" target="_blank" rel="noopener">${AL.icon('download', 14)} 前往下载</a></div>`).join('')}
            </div>
          </div>` : ''}
          <div style="display:grid;grid-template-columns:1fr 1fr;gap:20px;margin-top:24px" class="dl-grid">
            <div class="card">
              <div class="section-title">安装与初始化</div>
              <ol class="soft" style="font-size:13.5px;padding-left:18px;line-height:1.9;margin:0">${(d.steps || []).map((s) => `<li>${AL.esc(s)}</li>`).join('')}</ol>
              <div class="alert alert-warn mt-16" style="font-size:12.5px">${AL.esc(d.sha256_note || '')}</div>
            </div>
            <div class="card">
              <div class="section-title">常用命令</div>
              <div style="display:flex;flex-direction:column;gap:8px">
                ${(d.commands || []).map((c) => `<div><div class="muted" style="font-size:11.5px;margin-bottom:4px">${AL.esc(c.label)}</div><div class="code-block copyable" data-copy="${AL.esc(c.cmd)}" data-copy-msg="命令已复制" title="点击复制"><span class="code-prompt">$</span> ${AL.esc(c.cmd)}</div></div>`).join('')}
              </div>
            </div>
          </div>
          <div class="card cta-band mt-20">
            <div class="row between wrap gap-12">
              <div><div style="font-weight:600;margin-bottom:4px">本地管理面板已内嵌于 CLI</div><div class="muted" style="font-size:13px">默认监听 <span class="mono">127.0.0.1:19800</span> 并带访问令牌鉴权；运行 <span class="mono">agentlink panel --open</span> 即可打开可视化配置、日志、中继与诊断导出。</div></div>
              <a class="btn" href="#/register">${AL.icon('key', 15)} 先生成 Device Key</a>
            </div>
          </div>
        </div></section>
      </main>
      ${AL.footer()}`;
    AL.bindCommon(root);
    const dg = root.querySelector('.dl-grid');
    if (dg && window.innerWidth <= 800) dg.style.gridTemplateColumns = '1fr';
    const pg = root.querySelector('.device-grid');
    if (pg && window.innerWidth <= 900) pg.style.gridTemplateColumns = '1fr 1fr';
    if (pg && window.innerWidth <= 600) pg.style.gridTemplateColumns = '1fr';
  };

  AL.renderAbout = async function (root) {
    let page;
    try { page = await AL.loadPage('about'); } catch (e) {
      root.innerHTML = `<div class="empty-state" style="margin:80px auto;max-width:520px"><p>${AL.esc(e.message)}</p></div>`;
      return;
    }
    const intro = page.sections.intro || {};
    const values = (page.sections.values || {}).items || [];
    const story = page.sections.story || {};
    root.innerHTML = `
      ${AL.header('about')}
      <main>
        <section class="hero about-hero"><div class="container about-hero-inner">
          <div><div class="hero-badge"><span class="pulse-dot"></span>ABOUT AGENTLINK</div>
            <h1>${AL.esc(intro.title || '连接每一台设备，也连接每一位构建者')}</h1>
            <p class="lead">${AL.esc(intro.subtitle || '')}</p>
            <div class="row gap-8 wrap"><a class="btn btn-primary btn-lg" href="#/download">${AL.icon('download', 16)} 开始使用 AgentLink</a><a class="btn btn-lg" href="https://github.com/MrWoods1692/agentlink" target="_blank" rel="noopener">${AL.icon('external', 16)} GitHub 开源项目</a></div>
          </div>
          <div class="about-mark" aria-hidden="true"><span>${AL.icon('zap', 48)}</span><i></i><i></i><i></i></div>
        </div></section>
        <section class="section"><div class="container">
          <div class="section-head"><div class="eyebrow">OUR PRINCIPLES</div><h2>${AL.esc((page.sections.values || {}).title || '我们相信，好的基础设施应当简单可靠')}</h2></div>
          <div class="bento about-values">${values.map((item) => `<div class="bento-card"><div class="bento-icon">${AL.icon(item.icon || 'check', 22)}</div><h3>${AL.esc(item.title)}</h3><p>${AL.esc(item.desc)}</p></div>`).join('')}</div>
        </div></section>
        <section class="section section-alt"><div class="container about-story-grid">
          <div><div class="eyebrow">BUILT IN THE OPEN</div><h2>${AL.esc(story.title || '为 Agent 构建开放的基础设施')}</h2><p class="about-story-text">${AL.esc(story.description || '')}</p></div>
          <div class="about-links"><a class="card card-hover" href="https://github.com/MrWoods1692/agentlink" target="_blank" rel="noopener">${AL.icon('external', 22)}<div><h3>在 GitHub 上参与建设</h3><p>查看代码、提交问题与改进建议。</p></div>${AL.icon('chevron', 18)}</a><a class="card card-hover" href="#/relay">${AL.icon('globe', 22)}<div><h3>探索社区中继</h3><p>让闲置带宽成为开放的加密网络。</p></div>${AL.icon('chevron', 18)}</a><a class="card card-hover" href="#/legal/privacy">${AL.icon('shield', 22)}<div><h3>阅读隐私政策</h3><p>了解我们如何保护设备与账号数据。</p></div>${AL.icon('chevron', 18)}</a></div>
        </div></section>
        <section class="section"><div class="container"><div class="cta-band row between gap-16 wrap"><div><h2>从一台设备开始</h2><p class="muted">下载客户端，连接你的 AI Agent。</p></div><a class="btn btn-primary btn-lg" href="#/register">免费创建账号 ${AL.icon('chevron', 16)}</a></div></div></section>
      </main>${AL.footer()}`;
    AL.bindCommon(root);
  };

  AL.renderLegal = async function (root, slug) {
    let page;
    try {
      page = await AL.loadPage('legal');
    } catch (e) {
      root.innerHTML = `<div class="empty-state" style="margin:80px auto;max-width:520px"><p>${AL.esc(e.message)}</p></div>`;
      return;
    }
    const item = page.sections[slug] || { title: slug, body_md: '' };
    root.innerHTML = `
      ${AL.header('')}
      <main><section class="section" style="padding-top:48px"><div class="container" style="max-width:820px">
        <div class="card" style="padding:36px">
          <div class="row between wrap mb-16"><h1 style="margin:0;font-size:26px;letter-spacing:-.02em">${AL.esc(item.title || slug)}</h1><span class="badge badge-gray">更新于 ${AL.esc(item.updated || '-')}</span></div>
          <div class="row gap-8 mb-24"><a class="btn btn-sm ${slug === 'terms' ? 'btn-primary' : ''}" href="#/legal/terms">用户协议</a><a class="btn btn-sm ${slug === 'privacy' ? 'btn-primary' : ''}" href="#/legal/privacy">隐私政策</a><a class="btn btn-sm ${slug === 'rules' ? 'btn-primary' : ''}" href="#/legal/rules">使用规范</a></div>
          <div class="md-body">${AL.md(item.body_md || '', { escape: true })}</div>
        </div>
      </div></section></main>
      ${AL.footer()}`;
    AL.bindCommon(root);
  };
})();
