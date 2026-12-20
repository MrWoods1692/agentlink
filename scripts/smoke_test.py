#!/usr/bin/env python3
"""AgentLink end-to-end smoke test (requires a running server at http://127.0.0.1:8080)."""
import base64
import http.cookiejar
import json
import os
import re
import shutil
import subprocess
import sys
import time
import urllib.error
import urllib.request

BASE = os.environ.get("AL_BASE", "http://127.0.0.1:8080")
ADMIN_EMAIL = os.environ.get("AL_ADMIN_EMAIL", "")
ADMIN_PASSWORD = os.environ.get("AL_ADMIN_PASSWORD", "")
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CLI = os.path.join(ROOT, "target", "debug", "agentlink.exe" if os.name == "nt" else "agentlink")
HOMES = os.path.join(ROOT, "target", "smoke-homes")
PASSED = []
FAILED = []


def check(name, cond, detail=""):
    if cond:
        PASSED.append(name)
        print(f"  [PASS] {name}")
    else:
        FAILED.append(name)
        print(f"  [FAIL] {name} :: {detail}")


class Client:
    def __init__(self):
        self.jar = http.cookiejar.CookieJar()
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(self.jar))
        self.csrf = None

    def req(self, method, path, body=None, headers=None):
        data = None
        h = dict(headers or {})
        if body is not None:
            data = json.dumps(body).encode("utf-8")
            h.setdefault("Content-Type", "application/json")
        if method not in ("GET", "HEAD") and self.csrf:
            h.setdefault("X-CSRF-Token", self.csrf)
        req = urllib.request.Request(BASE + path, data=data, headers=h, method=method)
        try:
            with self.opener.open(req, timeout=30) as resp:
                raw = resp.read().decode("utf-8")
                try:
                    return resp.status, json.loads(raw)
                except Exception:
                    return resp.status, raw
        except urllib.error.HTTPError as e:
            raw = e.read().decode("utf-8")
            try:
                return e.code, json.loads(raw)
            except Exception:
                return e.code, raw


def solve_captcha(client, action):
    st, ch = client.req("POST", "/api/v1/captcha/slider/challenge", {"action": action})
    assert st == 200, (st, ch)
    width = ch["width"]
    nonce = ch["nonce"]
    samples = []
    steps = 36
    for i in range(steps + 1):
        u = i / steps
        # ease in-out => natural acceleration/deceleration
        e = u * u * (3 - 2 * u)
        t = u * 520.0
        x = e * width
        y = 16 + 2.2 * (0.5 - abs(u - 0.5)) * 2 + 1.2 * (1 if i % 2 == 0 else -1)
        samples.append({"t": round(t, 2), "x": round(x, 2), "y": round(y, 2)})
    st, res = client.req(
        "POST",
        "/api/v1/captcha/slider/verify",
        {"nonce": nonce, "action": action, "samples": samples, "duration_ms": 520.0},
    )
    assert st == 200, (st, res)
    return res["captcha_token"]


def run_cli(home, args, timeout=40):
    env = dict(os.environ)
    env["AGENTLINK_HOME"] = home
    # Use temp files instead of pipes so a detached daemon started by `agentlink start`
    # cannot keep stdout/stderr pipes open and block subprocess.run on Windows.
    out_path = os.path.join(HOMES, f"_cli_out_{os.getpid()}.txt")
    with open(out_path, "w", encoding="utf-8", errors="replace") as f:
        p = subprocess.run([CLI] + args, env=env, stdout=f, stderr=subprocess.STDOUT, timeout=timeout)
    with open(out_path, "r", encoding="utf-8", errors="replace") as f:
        text = f.read()
    return p.returncode, text


def read_config(home):
    txt = open(os.path.join(home, "config.toml"), encoding="utf-8").read()
    out = {}
    for k in ["key", "panel_port", "local_panel_token", "server_url", "device_id"]:
        m = re.search(rf'^{k}\s*=\s*(.+)$', txt, re.M)
        if m:
            v = m.group(1).strip().strip('"')
            out[k] = int(v) if v.isdigit() else v
    return out


def main():
    if os.path.isdir(HOMES):
        shutil.rmtree(HOMES, ignore_errors=True)
    os.makedirs(HOMES, exist_ok=True)

    check("admin credentials configured", bool(ADMIN_EMAIL and ADMIN_PASSWORD), "set AL_ADMIN_EMAIL and AL_ADMIN_PASSWORD")
    if not (ADMIN_EMAIL and ADMIN_PASSWORD):
        print("\nABORT: AL_ADMIN_EMAIL / AL_ADMIN_PASSWORD are required (no default admin account exists).")
        sys.exit(1)

    admin = Client()
    st, data = admin.req("POST", "/api/v1/auth/login", {"email": ADMIN_EMAIL, "password": ADMIN_PASSWORD})
    check("admin login", st == 200 and "user" in data, f"{st} {data}")
    admin.csrf = data.get("csrf_token")

    st, pub = admin.req("GET", "/api/v1/public/site-config")
    check("public site-config", st == 200 and pub.get("site_name") == "AgentLink", str(st))
    original_admin_email = pub.get("admin_contact_email", "")
    original_tagline = pub.get("site_tagline", "")
    st, stats = admin.req("GET", "/api/v1/public/stats")
    check("public stats", st == 200 and stats.get("total_users", 0) >= 1, str(stats))

    # Create key1
    st, k1 = admin.req("POST", "/api/v1/keys", {"remark": "smoke test machine"})
    check("create key1", st == 200 and str(k1.get("key", "")).startswith("al_live_"), f"{st} {k1}")
    key1 = k1["key"]
    key1_id = k1["id"]

    # CLI setup home A
    home_a = os.path.join(HOMES, "homeA")
    rc, out = run_cli(home_a, ["setup", "--server", BASE, "--key", key1, "--yes"])
    check("cli setup homeA", rc == 0 and "设备已绑定" in out, out[-600:])

    # Start daemon
    rc, out = run_cli(home_a, ["start"])
    check("cli start", rc == 0, out[-400:])
    time.sleep(3.5)

    cfg_a = read_config(home_a)
    st, keys = admin.req("GET", "/api/v1/keys")
    k1_row = next((k for k in keys.get("keys", []) if k["id"] == key1_id), None)
    check("device online in console", bool(k1_row and k1_row["status"] == "online"), str(k1_row))

    # Agent exec via HTTP (allow_all)
    st, res = admin.req("POST", "/api/v1/agent/exec", {"key": key1, "command": "echo hello_agentlink", "timeout_sec": 20})
    check("agent exec HTTP", st == 200 and res.get("exit_code") == 0 and "hello_agentlink" in res.get("stdout", ""), f"{st} {res}")
    check("agent exec route reported", res.get("route") in ("lan", "p2p", "public", "relay"), str(res.get("route")))

    # CLI exec with caller signature (self)
    rc, out = run_cli(home_a, ["exec", "--target", key1, "--cmd", "echo from_cli_exec"])
    check("cli exec signed", rc == 0 and "from_cli_exec" in out, out[-500:])

    # Status endpoint
    st, stdata = admin.req("GET", "/api/v1/agent/status?key=" + key1)
    check("agent status", st == 200 and stdata.get("online") is True, f"{st} {stdata}")
    rc, out = run_cli(home_a, ["status"])
    check("cli status shows online", rc == 0 and "云端状态    : 在线" in out, out[-500:])

    # Telemetry after a few seconds
    time.sleep(5)
    st, tele = admin.req("GET", f"/api/v1/keys/{key1_id}/telemetry")
    check("telemetry collected", st == 200 and tele.get("metrics") is not None and "cpu_percent" in (tele.get("metrics") or {}), f"{st} {str(tele)[:200]}")

    # Logs pull from local device via E2EE
    st, logs = admin.req("POST", f"/api/v1/keys/{key1_id}/logs/pull", {"category": "shell", "limit": 20, "offset": 0, "query": "hello_agentlink"})
    check("logs pull from device local", st == 200 and (logs.get("total", 0) >= 1) and any("echo hello_agentlink" in json.dumps(x) for x in logs.get("logs", [])), f"{st} {str(logs)[:300]}")

    # Local panel
    panel_url = f"http://127.0.0.1:{cfg_a['panel_port']}/?token={cfg_a['local_panel_token']}"
    try:
        with urllib.request.urlopen(panel_url, timeout=10) as r:
            html = r.read().decode("utf-8", "replace")
        check("local panel serves html", "AgentLink 本地管理面板" in html)
    except Exception as e:
        check("local panel serves html", False, str(e))
    try:
        req = urllib.request.Request(f"http://127.0.0.1:{cfg_a['panel_port']}/api/panel/status", headers={"X-Panel-Token": cfg_a["local_panel_token"]})
        with urllib.request.urlopen(req, timeout=10) as r:
            pstat = json.loads(r.read().decode("utf-8"))
        check("local panel status api", "metrics" in pstat and pstat.get("app_version"), str(pstat)[:120])
        req = urllib.request.Request(f"http://127.0.0.1:{cfg_a['panel_port']}/api/panel/overview", headers={"X-Panel-Token": cfg_a["local_panel_token"]})
        with urllib.request.urlopen(req, timeout=10) as r:
            pov = json.loads(r.read().decode("utf-8"))
        check("local panel overview api", pov.get("key", {}).get("key_display", "").startswith("al_live_"), str(pov)[:200])
    except Exception as e:
        check("local panel api", False, str(e))

    # Create key2 & key3, setup in separate homes (no daemon)
    st, k2 = admin.req("POST", "/api/v1/keys", {"remark": "caller allowed"})
    st, k3 = admin.req("POST", "/api/v1/keys", {"remark": "caller denied"})
    key2, key2_id = k2["key"], k2["id"]
    key3, key3_id = k3["key"], k3["id"]
    home_b = os.path.join(HOMES, "homeB")
    home_c = os.path.join(HOMES, "homeC")
    rc_b, out_b = run_cli(home_b, ["setup", "--server", BASE, "--key", key2, "--yes"])
    rc_c, out_c = run_cli(home_c, ["setup", "--server", BASE, "--key", key3, "--yes"])
    check("cli setup homeB/key2", rc_b == 0, out_b[-300:])
    check("cli setup homeC/key3", rc_c == 0, out_c[-300:])

    # ACL allow_list on key1 allowing key2 only
    st, acl = admin.req("PUT", f"/api/v1/keys/{key1_id}/acl", {"mode": "allow_list", "allowed_caller_key_ids": [key2_id]})
    check("set ACL allow_list", st == 200 and acl.get("mode") == "allow_list", f"{st} {acl}")

    st, denied = admin.req("POST", "/api/v1/agent/exec", {"key": key1, "command": "echo no_client", "timeout_sec": 10})
    check("ACL_CLIENT_REQUIRED for plain HTTP", st == 403 and denied.get("error") == "ACL_CLIENT_REQUIRED", f"{st} {denied}")

    rc, out = run_cli(home_b, ["exec", "--target", key1, "--cmd", "echo acl_allowed_ok"])
    check("ACL signed caller allowed", rc == 0 and "acl_allowed_ok" in out, out[-500:])

    rc, out = run_cli(home_c, ["exec", "--target", key1, "--cmd", "echo acl_should_deny"])
    check("ACL signed caller denied", rc != 0 and "ACL_KEY_DENIED" in out, out[-500:])

    # reset key3 -> old key invalid
    st, kr = admin.req("POST", f"/api/v1/keys/{key3_id}/reset")
    check("reset key3", st == 200 and kr.get("key", "").startswith("al_live_") and kr["key"] != key3, f"{st}")
    st, old = admin.req("GET", "/api/v1/agent/status?key=" + key3)
    check("old key invalid after reset", st == 401 and old.get("error") == "INVALID_KEY", f"{st} {old}")

    # ACL back to allow_all
    st, acl = admin.req("PUT", f"/api/v1/keys/{key1_id}/acl", {"mode": "allow_all", "allowed_callers": []})
    check("ACL reset allow_all", st == 200, f"{st} {acl}")

    # Relay heartbeat & contribution self-traffic exclusion
    st, rh = admin.req("POST", "/api/v1/relay/heartbeat", {"enabled": True, "node_name": "Smoke Test Node", "bandwidth_limit_mbps": 50, "measured_mbps": 12.5, "stable_online_seconds": 7200}, headers={"X-Agent-Key": key1})
    check("relay heartbeat register", st == 200 and rh.get("relay", {}).get("node_name") == "Smoke Test Node", f"{st} {rh}")
    relay_id = rh.get("relay", {}).get("id")
    st, tr = admin.req("POST", "/api/v1/relay/traffic", {"relay_node_id": relay_id, "raw_bytes": 1000000, "self_transfer_bytes": 400000}, headers={"X-Agent-Key": key1})
    check("relay traffic self-transfer excluded", st == 200 and tr.get("valid_bytes") == 600000 and tr.get("excluded_bytes") == 400000, f"{st} {tr}")
    st, rmap = admin.req("GET", "/api/v1/public/relay-map")
    check("public relay map includes node", st == 200 and any(n["node_name"] == "Smoke Test Node" for n in rmap.get("nodes", [])), str(st))
    st, lb = admin.req("GET", "/api/v1/public/leaderboard?period=month")
    check("leaderboard endpoint", st == 200 and isinstance(lb.get("entries"), list), str(st))
    rc, out = run_cli(home_a, ["relay", "status"])
    check("cli relay status", rc == 0 and "Smoke Test Node" in out, out[-500:])

    # Register = application + admin approval (no mailbox verification code / SMTP)
    test_email = f"smoke{int(time.time())}@gmail.com"
    user = Client()
    token = solve_captcha(user, "register")
    st, reg = user.req("POST", "/api/v1/auth/register", {"email": test_email, "password": "Harbor!Quartz2026", "nickname": "SmokeUser", "reason": "smoke test", "captcha_token": token})
    check("register request accepted", st == 202 and reg.get("status") == "pending", f"{st} {reg}")
    st, me_before = user.req("GET", "/api/v1/auth/me")
    check("pending applicant cannot login", st == 401, f"{st} {me_before}")
    st, pend = admin.req("GET", "/api/v1/admin/registrations?status=pending&q=" + test_email)
    reqs = [r for r in pend.get("requests", []) if r["email"] == test_email]
    check("pending registration listed", st == 200 and len(reqs) == 1, f"{st} {pend}")
    reg_id = reqs[0]["id"] if reqs else ""
    st, appr = admin.req("POST", f"/api/v1/admin/registrations/{reg_id}/approve", {})
    check("admin approve registration", st == 200 and appr.get("ok") is True, f"{st} {appr}")
    st, login_after = user.req("POST", "/api/v1/auth/login", {"email": test_email, "password": "Harbor!Quartz2026"})
    check("approved applicant can login", st == 200 and login_after.get("user", {}).get("nickname") == "SmokeUser", f"{st} {login_after}")
    user.csrf = login_after.get("csrf_token")
    st, me = user.req("GET", "/api/v1/auth/me")
    check("registered user me", st == 200 and me.get("user", {}).get("nickname") == "SmokeUser", str(st))
    user_id = login_after.get("user", {}).get("id")
    st, again = admin.req("POST", f"/api/v1/admin/registrations/{reg_id}/approve", {})
    check("duplicate approval rejected", st == 409 and again.get("error") == "REQUEST_REVIEWED", f"{st} {again}")

    # rejected application does not create an account
    rejected_email = f"smoke-reject{int(time.time())}@gmail.com"
    rejected = Client()
    token = solve_captcha(rejected, "register")
    st, rj = rejected.req("POST", "/api/v1/auth/register", {"email": rejected_email, "password": "Harbor!Quartz2026", "nickname": "RejectUser", "captcha_token": token})
    st, pend2 = admin.req("GET", "/api/v1/admin/registrations?status=pending&q=" + rejected_email)
    r2 = next((r for r in pend2.get("requests", []) if r["email"] == rejected_email), None)
    if r2:
        st, rej = admin.req("POST", f"/api/v1/admin/registrations/{r2['id']}/reject", {"note": "smoke reject"})
        check("admin reject registration", st == 200 and rej.get("ok") is True, f"{st} {rej}")
    else:
        check("admin reject registration", False, str(pend2))
    st, rl = rejected.req("POST", "/api/v1/auth/login", {"email": rejected_email, "password": "Harbor!Quartz2026"})
    check("rejected applicant cannot login", st == 401, f"{st} {rl}")

    # mailbox verification codes & SMTP were removed
    st, rs = user.req("POST", "/api/v1/auth/reset/send", {"email": test_email})
    check("reset/send endpoint removed", st == 404, f"{st} {rs}")
    st, rc2 = user.req("POST", "/api/v1/auth/reset/confirm", {"email": test_email, "new_password": "NewHarbor@2027!"})
    check("reset/confirm endpoint removed", st == 404, f"{st} {rc2}")
    st, eb = user.req("POST", "/api/v1/account/emails/request", {"email": "x@gmail.com"})
    check("email bind request removed", st == 404, f"{st} {eb}")
    st, ev = user.req("POST", "/api/v1/account/emails/verify", {"email": "x@gmail.com"})
    check("email bind verify removed", st == 404, f"{st} {ev}")
    st, st_ = admin.req("POST", "/api/v1/admin/smtp/test", {"to": test_email})
    check("smtp test endpoint removed", st == 404, f"{st} {st_}")

    # weak password rejected (logged in user changing password)
    st, weak = user.req("PUT", "/api/v1/account/password", {"old_password": "Harbor!Quartz2026", "new_password": "1234567890"})
    check("weak password rejected", st == 400 and weak.get("error") == "WEAK_PASSWORD", f"{st} {weak}")

    # profile update + hide leaderboard
    st, prof = user.req("PUT", "/api/v1/account/profile", {"nickname": "Smoke Tester", "bio": "hello <script>alert(1)</script>", "hide_on_leaderboard": True})
    check("profile update sanitized", st == 200 and prof.get("hide_on_leaderboard") is True, f"{st} {prof}")
    st, me2 = user.req("GET", "/api/v1/auth/me")
    check("profile bio xss sanitized", "<script>" not in json.dumps(me2, ensure_ascii=False), json.dumps(me2, ensure_ascii=False)[:200])

    # admin ban user -> user me blocked & login blocked with admin email; unban works
    st, ban = admin.req("POST", f"/api/v1/admin/users/{user_id}/ban", {"reason": "smoke test ban"})
    check("admin ban user", st == 200, f"{st} {ban}")
    st, blocked = user.req("GET", "/api/v1/auth/me")
    check("banned user blocked with admin_email", st == 403 and blocked.get("error") == "ACCOUNT_BANNED" and blocked.get("admin_email") == ADMIN_EMAIL, f"{st} {blocked}")
    login_try = Client()
    st, lb2 = login_try.req("POST", "/api/v1/auth/login", {"email": test_email, "password": "Harbor!Quartz2026"})
    check("banned user login blocked", st == 403 and lb2.get("error") == "ACCOUNT_BANNED", f"{st} {lb2}")
    st, ban_again = admin.req("POST", f"/api/v1/admin/users/{user_id}/ban", {"reason": "x"})
    st, unban = admin.req("POST", f"/api/v1/admin/users/{user_id}/unban")
    check("admin unban user", st == 200, f"{st} {unban}")

    # admin announcements CRUD + public visibility
    st, ann = admin.req("POST", "/api/v1/admin/announcements", {"title": "Smoke 公告 <script>alert(1)</script>", "content_md": "**smoke** body <img src=x onerror=alert(1)>", "category": "system", "level": "urgent", "placements": ["banner", "console"], "target_scope": "all", "is_pinned": True, "status": "published"})
    check("admin create announcement", st == 200, f"{st} {ann}")
    ann_id = ann.get("id")
    st, pubs = admin.req("GET", "/api/v1/public/announcements")
    found = next((a for a in pubs.get("announcements", []) if a["id"] == ann_id), None)
    check("announcement publicly visible & xss cleaned", found is not None and "<script>" not in json.dumps(found, ensure_ascii=False) and "<img" not in json.dumps(found, ensure_ascii=False), str(found)[:300])
    st, _ = admin.req("DELETE", f"/api/v1/admin/announcements/{ann_id}")
    check("delete announcement", st == 200, str(st))

    # settings update & public reflect
    st, su = admin.req("PUT", "/api/v1/admin/settings", {"admin_contact_email": "support@agentlink.dev", "site_tagline": "smoke tagline"})
    check("admin update settings", st == 200, f"{st} {su}")
    st, pub2 = admin.req("GET", "/api/v1/public/site-config")
    check("public settings hot updated", pub2.get("admin_contact_email") == "support@agentlink.dev", str(pub2.get("admin_contact_email")))
    admin.req("PUT", "/api/v1/admin/settings", {"admin_contact_email": original_admin_email, "site_tagline": original_tagline})

    # CMS page direct save & public page
    st, pg = admin.req("GET", "/api/v1/admin/pages")
    home_page = pg.get("pages", {}).get("home", {})
    original_sec = home_page.get("sections", {})
    home_sec = {k: dict(v) if isinstance(v, dict) else v for k, v in original_sec.items()}
    home_sec["hero"] = dict(home_sec.get("hero", {}), badge="SMOKE-CMS-BADGE")
    st, sd = admin.req("PUT", "/api/v1/admin/pages/home", {"sections": home_sec})
    check("cms save", st == 200 and sd.get("updated_at"), f"{st} {sd}")
    st, pp = admin.req("GET", "/api/v1/public/pages/home")
    check("public page reflects cms", pp.get("sections", {}).get("hero", {}).get("badge") == "SMOKE-CMS-BADGE", str(pp.get("sections", {}).get("hero")))
    check("cms has no version", "version" not in pp and "version" not in home_page, str(pp.get("version")))
    if original_sec:
        st, _ = admin.req("PUT", "/api/v1/admin/pages/home", {"sections": original_sec})
        check("cms restore", st == 200, str(st))

    # user types create/delete
    st, ut = admin.req("POST", "/api/v1/admin/user-types", {"code": "smoke_type", "name": "冒烟类型", "api_rpm": 10, "max_exec_timeout_sec": 30, "allow_relay": False, "is_admin_unlimited": False})
    check("create user type", st == 200, f"{st} {ut}")
    st, uts = admin.req("GET", "/api/v1/admin/user-types")
    sm = next((t for t in uts.get("user_types", []) if t["code"] == "smoke_type"), None)
    if sm:
        st, _ = admin.req("DELETE", f"/api/v1/admin/user-types/{sm['id']}")
        check("delete user type", st == 200, str(st))
    else:
        check("delete user type", False, "created type not found")

    # audit logs
    st, au = admin.req("GET", "/api/v1/admin/audit?limit=20")
    check("audit logs recorded", st == 200 and au.get("total", 0) > 0, str(st))

    # CLI relay toggle / net mode / help
    rc, out = run_cli(home_a, ["net", "mode", "proxy", "--proxy", "http://127.0.0.1:7890"])
    check("cli net mode proxy", rc == 0 and "proxy" in out, out[-300:])
    rc, out = run_cli(home_a, ["net", "mode", "direct"])
    check("cli net mode direct", rc == 0, out[-300:])
    rc, out = run_cli(home_a, ["relay", "limit", "10mbps"])
    check("cli relay limit", rc == 0 and "10" in out, out[-300:])
    rc, out = run_cli(home_a, ["net", "public-endpoint", "set", "--host", "127.0.0.1", "--external-port", str(cfg_a["panel_port"]), "--local-port", "19900", "--proto", "tcp"])
    check("cli public endpoint probe (dev allow private)", rc == 0 and "通过" in out, out[-400:])

    # stop daemon
    rc, out = run_cli(home_a, ["stop"])
    check("cli stop daemon", rc == 0, out[-300:])

    print("\n==========================================")
    print(f"PASSED: {len(PASSED)}  FAILED: {len(FAILED)}")
    if FAILED:
        print("FAILED CASES:")
        for f in FAILED:
            print(" -", f)
        sys.exit(1)


if __name__ == "__main__":
    try:
        main()
    finally:
        pass
