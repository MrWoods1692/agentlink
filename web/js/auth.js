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
        <h1>${AL.esc(page.title || '创建 AgentLink 账号')}</h1>
        <p class="sub">${AL.esc(page.subtitle || '')}</p>
        ${site.register_enabled === false ? '<div class="alert alert-warn">当前站点已关闭注册，请联系管理员。</div>' : ''}
        <div id="reg-alert"></div>
        <form id="reg-form">
          <div class="field"><label>昵称</label><input class="input" id="reg-nickname" placeholder="2–24 个字符，支持中文 / 字母 / 数字" maxlength="24" required></div>
          <div class="field"><label>知名邮箱</label><input class="input" id="reg-email" type="email" placeholder="you@gmail.com" required autocomplete="email"><div class="hint">支持域名：${AL.esc(domains)} 等（管理员后台可维护白名单）</div></div>
          <div class="field"><label>密码</label><input class="input" id="reg-password" type="password" placeholder="设置高强度密码" required autocomplete="new-password">
            <div class="pw-rules" id="pw-rules"></div>
            <div class="hint">${AL.esc(page.password_hint || '密码需 10–64 位，至少包含大写字母、小写字母、数字、特殊符号中的 3 类。')}</div>
          </div>
          <div class="field"><label>确认密码</label><input class="input" id="reg-password2" type="password" placeholder="再次输入密码" required autocomplete="new-password"></div>
          ${site.captcha_enabled !== false ? '<div id="reg-captcha"></div>' : ''}
          <button class="btn btn-primary btn-block btn-lg" id="reg-submit" type="submit">创建账号并进入控制台</button>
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
      btn.textContent = '创建中…';
      try {
        const res = await AL.api('/api/v1/auth/register', { method: 'POST', body: { email, password, nickname, captcha_token: captchaToken } });
        AL.state.me = res.user;
        AL.state.csrf = res.csrf_token;
        AL.toast('注册成功，已自动登录');
        location.hash = '#/console';
      } catch (err) {
        if (err.code !== 'ACCOUNT_BANNED') alertEl.innerHTML = `<div class="alert alert-error">${AL.esc(err.message)}</div>`;
        captchaToken = '';
        if (regWidget) regWidget.reset();
        btn.disabled = false;
        btn.textContent = '创建账号并进入控制台';
      }
    });
  };

  AL.renderReset = async function (root) {
    let site;
    try {
      site = await AL.loadSite();
    } catch (e) {
      root.innerHTML = `<div class="empty-state" style="margin:80px auto;max-width:520px"><p>${AL.esc(e.message)}</p></div>`;
      return;
    }
    const emailVerifyOn = site.email_verification_enabled !== false;
    authShell(
      root,
      `<div class="auth-card wide">
        <h1>重置密码</h1>
        <p class="sub">${emailVerifyOn ? '通过注册邮箱接收 6 位一次性验证码（10 分钟有效），验证通过后设置新密码。' : '输入注册邮箱并设置新密码即可完成重置（当前站点已关闭邮箱验证码验证）。'}</p>
        <div id="reset-alert"></div>
        <div id="reset-step1">
          <div class="field"><label>注册邮箱</label><input class="input" id="reset-email" type="email" placeholder="you@gmail.com" required></div>
          ${emailVerifyOn && site.captcha_enabled !== false ? '<div id="reset-captcha"></div>' : ''}
          <button class="btn btn-primary btn-block" id="reset-send" type="button">${emailVerifyOn ? '发送重置验证码' : '下一步'}</button>
        </div>
        <div id="reset-step2" class="hidden">
          ${emailVerifyOn ? '<div class="field"><label>邮箱验证码（6 位数字）</label><input class="input mono" id="reset-code" maxlength="6" placeholder="000000"></div>' : ''}
          <div class="field"><label>新密码</label><input class="input" id="reset-pw" type="password" placeholder="设置新的高强度密码" autocomplete="new-password"><div class="hint">需满足：10–64 位、至少 3 类字符、不与邮箱相同或包含邮箱前缀、非弱密码/序列</div></div>
          <div class="field"><label>确认新密码</label><input class="input" id="reset-pw2" type="password" placeholder="再次输入新密码" autocomplete="new-password"></div>
          <button class="btn btn-primary btn-block" id="reset-confirm" type="button">确认重置密码</button>
        </div>
        <p class="muted center mt-20" style="font-size:13px"><a href="#/login" style="color:var(--cyan)">← 返回登录</a></p>
      </div>`
    );
    const alertEl = root.querySelector('#reset-alert');
    let captchaToken = '';
    let widget = null;
    if (emailVerifyOn && site.captcha_enabled !== false && root.querySelector('#reset-captcha')) {
      widget = AL.mountCaptcha(root.querySelector('#reset-captcha'), 'reset_pwd', (tok) => {
        captchaToken = tok;
      });
    }
    const emailInput = root.querySelector('#reset-email');
    root.querySelector('#reset-send').addEventListener('click', async (e) => {
      const btn = e.currentTarget;
      const email = emailInput.value.trim();
      alertEl.innerHTML = '';
      if (!email) {
        alertEl.innerHTML = '<div class="alert alert-error">请输入注册邮箱</div>';
        return;
      }
      if (emailVerifyOn && site.captcha_enabled !== false && !captchaToken) {
        alertEl.innerHTML = '<div class="alert alert-warn">请先完成滑块人机验证</div>';
        return;
      }
      // 关闭邮箱验证码时无需发送验证码，直接进入设置新密码步骤
      if (!emailVerifyOn) {
        root.querySelector('#reset-step1').classList.add('hidden');
        root.querySelector('#reset-step2').classList.remove('hidden');
        alertEl.innerHTML = '';
        return;
      }
      btn.disabled = true;
      btn.textContent = '发送中…';
      try {
        const res = await AL.api('/api/v1/auth/reset/send', { method: 'POST', body: { email, captcha_token: captchaToken } });
        root.querySelector('#reset-step2').classList.remove('hidden');
        alertEl.innerHTML = `<div class="alert alert-success">${AL.esc(res.message)}${res.dev_code ? `<br>开发模式验证码：<b class="mono" style="font-size:16px;letter-spacing:2px">${AL.esc(res.dev_code)}</b>` : ''}</div>`;
        btn.disabled = false;
        btn.textContent = '重新发送（60 秒冷却）';
        captchaToken = '';
        if (widget) widget.reset();
      } catch (err) {
        alertEl.innerHTML = `<div class="alert alert-error">${AL.esc(err.message)}</div>`;
        btn.disabled = false;
        btn.textContent = '发送重置验证码';
        if (widget) {
          captchaToken = '';
          widget.reset();
        }
      }
    });
    root.querySelector('#reset-confirm').addEventListener('click', async (e) => {
      const btn = e.currentTarget;
      const email = emailInput.value.trim();
      const codeEl = root.querySelector('#reset-code');
      const new_password = root.querySelector('#reset-pw').value;
      const new_password2 = root.querySelector('#reset-pw2').value;
      alertEl.innerHTML = '';
      if (new_password !== new_password2) {
        alertEl.innerHTML = '<div class="alert alert-error">两次输入的新密码不一致</div>';
        return;
      }
      const payload = { email, new_password };
      if (codeEl) {
        const code = codeEl.value.trim();
        if (!code) {
          alertEl.innerHTML = '<div class="alert alert-error">请输入邮箱验证码</div>';
          return;
        }
        payload.code = code;
      }
      btn.disabled = true;
      btn.textContent = '重置中…';
      try {
        const res = await AL.api('/api/v1/auth/reset/confirm', { method: 'POST', body: payload });
        alertEl.innerHTML = `<div class="alert alert-success">${AL.esc(res.message)} <a href="#/login" style="color:var(--cyan);text-decoration:underline">前往登录</a></div>`;
        root.querySelector('#reset-step2').classList.add('hidden');
        root.querySelector('#reset-step1').classList.add('hidden');
      } catch (err) {
        alertEl.innerHTML = `<div class="alert alert-error">${AL.esc(err.message)}</div>`;
      } finally {
        btn.disabled = false;
        btn.textContent = '确认重置密码';
      }
    });
  };
})();
