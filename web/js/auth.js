(function () {
  const AL = (window.AL = window.AL || {});

  function oauthButtons(site) {
    const gh = site.oauth && site.oauth.github && site.oauth.github.enabled;
    const ld = site.oauth && site.oauth.linuxdo && site.oauth.linuxdo.enabled;
    if (!gh && !ld) return '';
    return `<div class="auth-divider">或使用第三方账号快捷登录</div>
      <div class="oauth-btns">
        ${gh ? `<a class="oauth-btn" href="/api/v1/auth/oauth/github/start"><svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor"><path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82a7.4 7.4 0 0 1 2-.27c.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0 0 16 8c0-4.42-3.58-8-8-8z"/></svg>使用 GitHub 登录</a>` : ''}
        ${ld ? `<a class="oauth-btn" href="/api/v1/auth/oauth/linuxdo/start"><span style="font-weight:800;color:var(--accent)">L</span>使用 LinuxDo 登录</a>` : ''}
      </div>`;
  }

  function authShell(root, inner) {
    root.innerHTML = `${AL.header('')}<div class="auth-wrap">${inner}</div>${AL.footer()}`;
    AL.bindCommon(root);
  }

  AL.renderLogin = async function (root) {
    let site;
    try {
      site = await AL.loadSite();
    } catch (e) {
      root.innerHTML = `<div class="empty-state" style="margin:80px auto;max-width:520px"><p>${AL.esc(e.message)}</p></div>`;
      return;
    }
    const page = (await AL.loadPage('auth')).sections.login || {};
    const oauthErr = AL.query('oauth_error');
    authShell(
      root,
      `<div class="auth-card">
        <h1>${AL.esc(page.title || '欢迎回来')}</h1>
        <p class="sub">${AL.esc(page.subtitle || '登录 AgentLink 控制台，管理你的设备、Key 与中继节点。')}</p>
        ${oauthErr ? `<div class="alert alert-error">第三方登录失败：${AL.esc(oauthErr)}</div>` : ''}
        <div id="login-alert"></div>
        <form id="login-form" autocomplete="on">
          <div class="field"><label>邮箱或用户名</label><input class="input" id="login-email" type="text" placeholder="you@gmail.com 或用户名" required autocomplete="username"></div>
          <div class="field"><label>密码</label><input class="input" id="login-password" type="password" placeholder="输入密码" required autocomplete="current-password"></div>
          <div id="login-captcha" class="hidden"></div>
          <div class="row between mb-16" style="font-size:12.5px"><span></span><a href="#/reset" style="color:var(--cyan)">忘记密码？</a></div>
          <button class="btn btn-primary btn-block btn-lg" id="login-submit" type="submit">登录</button>
        </form>
        ${oauthButtons(site)}
        <p class="muted center mt-20" style="font-size:13px">还没有账号？<a href="#/register" style="color:var(--cyan)">免费注册</a></p>
      </div>`
    );
    const alertEl = root.querySelector('#login-alert');
    const captchaWrap = root.querySelector('#login-captcha');
    let captchaToken = '';
    let captchaWidget = null;
    const showCaptcha = () => {
      captchaWrap.classList.remove('hidden');
      captchaToken = '';
      if (!captchaWidget) {
        captchaWrap.innerHTML = '<div id="login-captcha-mount"></div>';
        captchaWidget = AL.mountCaptcha(captchaWrap.querySelector('#login-captcha-mount'), 'login', (tok) => {
          captchaToken = tok;
        });
      } else {
        captchaWidget.reset();
      }
    };
    root.querySelector('#login-form').addEventListener('submit', async (e) => {
      e.preventDefault();
      const btn = root.querySelector('#login-submit');
      const email = root.querySelector('#login-email').value.trim();
      const password = root.querySelector('#login-password').value;
      btn.disabled = true;
      btn.textContent = '登录中…';
      alertEl.innerHTML = '';
      try {
        const body = { email, password };
        if (captchaToken) body.captcha_token = captchaToken;
        const res = await AL.api('/api/v1/auth/login', { method: 'POST', body });
        AL.state.me = res.user;
        AL.state.csrf = res.csrf_token;
        AL.toast('登录成功，欢迎回来 ' + res.user.nickname);
        location.hash = '#/console';
      } catch (err) {
        if (err.code === 'ACCOUNT_BANNED') {
          // modal already shown
        } else if (err.code === 'CAPTCHA_REQUIRED') {
          showCaptcha();
          alertEl.innerHTML = `<div class="alert alert-warn">${AL.esc(err.message)}</div>`;
        } else {
          alertEl.innerHTML = `<div class="alert alert-error">${AL.esc(err.message)}</div>`;
          if (captchaWidget) {
            captchaToken = '';
            captchaWidget.reset();
          }
        }
      } finally {
        btn.disabled = false;
        btn.textContent = '登录';
      }
    });

    // If already logged in, still show login? redirect to console
    if (AL.state.me) location.hash = '#/console';
  };

  function pwChecks(pw, email) {
    const hasUpper = /[A-Z]/.test(pw);
    const hasLower = /[a-z]/.test(pw);
    const hasDigit = /\d/.test(pw);
    const hasSpecial = /[^A-Za-z0-9\s]/.test(pw);
    const classes = [hasUpper, hasLower, hasDigit, hasSpecial].filter(Boolean).length;
    const lenOk = pw.length >= 10 && pw.length <= 64;
    const notEmail = !email || (pw.toLowerCase() !== email.toLowerCase() && !(email.split('@')[0].length >= 4 && pw.toLowerCase().includes(email.split('@')[0].toLowerCase())));
    return [
      { ok: lenOk, label: '长度 10–64 位' },
      { ok: classes >= 3, label: '含大写/小写/数字/符号中 3 类' },
      { ok: notEmail && pw.length > 0, label: '不与邮箱相同或包含邮箱前缀' },
      { ok: pw.length > 0 && !/(.)\1{3,}/.test(pw), label: '无 4 位以上重复字符' },
    ];
  }

  AL.renderRegister = async function (root) {
    let site;
    try {
      site = await AL.loadSite();
    } catch (e) {
      root.innerHTML = `<div class="empty-state" style="margin:80px auto;max-width:520px"><p>${AL.esc(e.message)}</p></div>`;
      return;
    }
    const page = (await AL.loadPage('auth')).sections.register || {};
    const domains = (site.email_whitelist || []).slice(0, 8).join(' / ');
    authShell(
      root,
      `<div class="auth-card wide">
        <h1>${AL.esc(page.title || '申请 AgentLink 账号')}</h1>
        <p class="sub">${AL.esc(page.subtitle || 'AgentLink 采用申请审批制：提交申请后由管理员审核，通过后即可登录使用。')}</p>
        ${site.register_enabled === false ? '<div class="alert alert-warn">当前站点暂未开放注册申请，请联系管理员。</div>' : ''}
        <div id="reg-alert"></div>
        <form id="reg-form">
          <div class="field"><label>昵称</label><input class="input" id="reg-nickname" placeholder="2–24 个字符，支持中文 / 字母 / 数字" maxlength="24" required></div>
          <div class="field"><label>常用邮箱</label><input class="input" id="reg-email" type="email" placeholder="you@gmail.com" required autocomplete="email"><div class="hint">支持域名：${AL.esc(domains)} 等；该邮箱将作为登录账号。</div></div>
          <div class="field"><label>密码</label><input class="input" id="reg-password" type="password" placeholder="设置高强度密码" required autocomplete="new-password">
            <div class="pw-rules" id="pw-rules"></div>
            <div class="hint">${AL.esc(page.password_hint || '密码需 10–64 位，至少包含大写字母、小写字母、数字、特殊符号中的 3 类。')}</div>
          </div>
          <div class="field"><label>确认密码</label><input class="input" id="reg-password2" type="password" placeholder="再次输入密码" required autocomplete="new-password"></div>
          <div class="field"><label>申请说明（可选）</label><input class="input" id="reg-reason" placeholder="简单说明用途，便于管理员审核" maxlength="200"></div>
          ${site.captcha_enabled !== false ? '<div id="reg-captcha"></div>' : ''}
          <button class="btn btn-primary btn-block btn-lg" id="reg-submit" type="submit"${site.register_enabled === false ? ' disabled' : ''}>提交注册申请</button>
        </form>
        ${oauthButtons(site)}
        <p class="muted center mt-20" style="font-size:13px">已有账号？<a href="#/login" style="color:var(--cyan)">直接登录</a></p>
      </div>`
    );
    const alertEl = root.querySelector('#reg-alert');
    const pwInput = root.querySelector('#reg-password');
    const emailInput = root.querySelector('#reg-email');
    const rulesEl = root.querySelector('#pw-rules');
    const renderRules = () => {
      const checks = pwChecks(pwInput.value, emailInput.value.trim());
      rulesEl.innerHTML = checks.map((c) => `<span class="${c.ok ? 'ok' : 'bad'}">${c.ok ? '✓' : '○'} ${c.label}</span>`).join('');
    };
    pwInput.addEventListener('input', renderRules);
    emailInput.addEventListener('input', renderRules);
    renderRules();
    let captchaToken = '';
    let regWidget = null;
    if (site.captcha_enabled !== false) {
      regWidget = AL.mountCaptcha(root.querySelector('#reg-captcha'), 'register', (tok) => {
        captchaToken = tok;
      });
    }
    root.querySelector('#reg-form').addEventListener('submit', async (e) => {
      e.preventDefault();
      const btn = root.querySelector('#reg-submit');
      const email = emailInput.value.trim();
      const password = pwInput.value;
      const password2 = root.querySelector('#reg-password2').value;
      const nickname = root.querySelector('#reg-nickname').value.trim();
      const reason = root.querySelector('#reg-reason').value.trim();
      alertEl.innerHTML = '';
      if (password !== password2) {
        alertEl.innerHTML = '<div class="alert alert-error">两次输入的密码不一致</div>';
        return;
      }
      const checks = pwChecks(password, email);
      if (checks.some((c) => !c.ok)) {
        alertEl.innerHTML = '<div class="alert alert-error">密码不符合安全策略，请按提示调整</div>';
        return;
      }
      if (site.captcha_enabled !== false && !captchaToken) {
        alertEl.innerHTML = '<div class="alert alert-warn">请先完成滑块人机验证</div>';
        return;
      }
      btn.disabled = true;
      btn.textContent = '提交中…';
      try {
        const res = await AL.api('/api/v1/auth/register', { method: 'POST', body: { email, password, nickname, reason, captcha_token: captchaToken } });
        const card = root.querySelector('.auth-card');
        card.innerHTML = `<div class="empty-state" style="padding:8px 0">
          <h1 style="font-size:20px">申请已提交</h1>
          <p class="muted" style="font-size:13.5px;line-height:1.7">${AL.esc(res.message || '管理员审核通过后即可登录')}。<br>审核结果将通过站内公告告知，请稍后再尝试登录。</p>
          <a class="btn btn-primary" href="#/login" style="margin-top:16px">返回登录</a>
        </div>`;
        AL.toast('注册申请已提交，等待管理员审核');
      } catch (err) {
        alertEl.innerHTML = `<div class="alert alert-error">${AL.esc(err.message)}</div>`;
        captchaToken = '';
        if (regWidget) regWidget.reset();
        btn.disabled = false;
        btn.textContent = '提交注册申请';
      }
    });
  };

  AL.renderReset = async function (root) {
    let site = {};
    try {
      site = await AL.loadSite();
    } catch (e) {
      // 站点配置加载失败不影响说明页展示
    }
    const contact = (site.admin_contact_email || '').trim();
    authShell(
      root,
      `<div class="auth-card wide">
        <h1>找回密码</h1>
        <p class="sub">AgentLink 不通过邮箱发送验证码，密码重置由管理员人工处理。</p>
        <div class="stack-16">
          <div class="alert alert-info">
            <b>已登录？</b> 进入控制台「账号安全」即可直接修改密码。
          </div>
          <div class="alert alert-warn">
            <b>忘记密码？</b> 请使用注册邮箱联系管理员${contact ? `（<a href="mailto:${AL.esc(contact)}" style="color:inherit;text-decoration:underline">${AL.esc(contact)}</a>）` : ''}，说明账号邮箱并申请重置。
          </div>
        </div>
        <a class="btn btn-primary btn-block mt-20" href="#/login">返回登录</a>
        <a class="btn btn-secondary btn-block mt-12" href="#/">返回首页</a>
      </div>`
    );
  };
})();
