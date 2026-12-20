(function () {
  const AL = (window.AL = window.AL || {});
  const root = document.getElementById('app');
  let routeSeq = 0;

  function parseHash() {
    let h = location.hash || '#/';
    h = h.replace(/^#/, '');
    const [pathPart, queryPart] = h.split('?');
    const parts = (pathPart || '/').split('/').filter(Boolean);
    return { parts, query: queryPart || '' };
  }

  async function route() {
    const seq = ++routeSeq;
    AL.runCleanups();
    AL.closeModal();
    if (window.innerWidth <= 1024) {
      const sb = document.getElementById('console-sidebar');
      if (sb) sb.classList.remove('open');
    }
    const guard = () => seq === routeSeq;
    const { parts } = parseHash();
    const p0 = parts[0] || '';
    try {
      if (!p0) {
        await AL.renderHome(root);
      } else if (p0 === 'relay') {
        await AL.renderRelayPage(root);
      } else if (p0 === 'download') {
        await AL.renderDownload(root);
      } else if (p0 === 'docs') {
        await AL.renderDocs(root, (parts[1] || '').toLowerCase());
      } else if (p0 === 'about') {
        await AL.renderAbout(root);
      } else if (p0 === 'legal') {
        await AL.renderLegal(root, parts[1] || 'terms');
      } else if (p0 === 'login') {
        await AL.renderLogin(root);
      } else if (p0 === 'register') {
        await AL.renderRegister(root);
      } else if (p0 === 'reset') {
        await AL.renderReset(root);
      } else if (p0 === 'console') {
        const me = AL.state.me || (await AL.refreshMe());
        if (!guard()) return;
        if (!me) {
          if (!document.querySelector('.ban-modal')) location.hash = '#/login';
          return;
        }
        const section = parts[1] || 'overview';
        const renderers = {
          overview: AL.renderConsoleOverview,
          keys: AL.renderConsoleKeys,
          terminal: AL.renderConsoleTerminal,
          acl: AL.renderConsoleAcl,
          relay: AL.renderConsoleRelay,
          logs: AL.renderConsoleLogs,
          skill: AL.renderConsoleSkill,
          announcements: AL.renderConsoleAnnouncements,
          security: AL.renderConsoleSecurity,
        };
        const fn = renderers[section] || AL.renderConsoleOverview;
        await fn(root);
      } else if (p0 === 'admin') {
        await AL.renderAdmin(root, parts[1] || 'overview');
      } else {
        root.innerHTML = `<div class="empty-state" style="margin:100px auto;max-width:480px"><h3>页面不存在</h3><p>你访问的页面不存在或已被移动。</p><a class="btn btn-primary" href="#/">返回首页</a></div>`;
      }
    } catch (e) {
      if (!guard()) return;
      if (e && e.code === 'ACCOUNT_BANNED') return;
      root.innerHTML = `<div class="empty-state" style="margin:100px auto;max-width:520px"><h3>页面渲染出错</h3><p>${AL.esc(e && e.message ? e.message : String(e))}</p><button class="btn btn-primary" onclick="AL.rerender()">重试</button> <a class="btn" href="#/">返回首页</a></div>`;
    }
    window.scrollTo(0, 0);
  }

  AL.rerender = function () {
    route();
  };

  window.addEventListener('hashchange', () => {
    route();
  });

  (async function init() {
    try {
      await AL.loadSite();
    } catch (e) {
      console.warn('site config load failed', e);
    }
    await AL.refreshMe();
    await route();
  })();
})();
