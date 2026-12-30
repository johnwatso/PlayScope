"""Optional password authentication for the PlayScope dashboard. Python stdlib only.

Disabled by default (zero friction on a home LAN). Enable by setting DASHBOARD_PASSWORD or
DASHBOARD_PASSWORD_FILE. Sessions use an HMAC-SHA256 signed HttpOnly cookie.
"""
from __future__ import annotations

import base64
import hashlib
import hmac
import secrets
import time
from http.cookies import SimpleCookie
from pathlib import Path

COOKIE_NAME = "playscope_session"
SESSION_TTL = 30 * 86400  # 30 days


def _load_or_create_secret(data_dir: Path) -> bytes:
    path = data_dir / "session-secret"
    try:
        if path.is_file():
            raw = path.read_bytes().strip()
            if len(raw) >= 32:
                return raw
    except OSError:
        pass
    key = secrets.token_hex(32).encode("ascii")
    try:
        data_dir.mkdir(parents=True, exist_ok=True)
        tmp = data_dir / "session-secret.new"
        tmp.write_bytes(key)
        tmp.chmod(0o600)
        tmp.replace(path)
    except OSError:
        pass
    return key


class Auth:
    def __init__(self, password: str, data_dir: Path) -> None:
        self._password = (password or "").strip()
        self._data_dir = Path(data_dir)
        self._secret: bytes | None = None

    @property
    def enabled(self) -> bool:
        return bool(self._password)

    def _key(self) -> bytes:
        if self._secret is None:
            self._secret = _load_or_create_secret(self._data_dir)
        return self._secret

    def check_password(self, candidate: str) -> bool:
        if not self.enabled or not isinstance(candidate, str):
            return False
        a = hashlib.sha256(self._password.encode("utf-8")).digest()
        b = hashlib.sha256(candidate.encode("utf-8")).digest()
        return hmac.compare_digest(a, b)

    def issue_token(self, now: int | None = None) -> str:
        exp = int(now if now is not None else time.time()) + SESSION_TTL
        payload = f"v1.{exp}.{secrets.token_urlsafe(12)}".encode("ascii")
        sig = hmac.new(self._key(), payload, hashlib.sha256).digest()
        return base64.urlsafe_b64encode(payload).decode("ascii") + "." + base64.urlsafe_b64encode(sig).decode("ascii")

    def verify_token(self, token: str, now: int | None = None) -> bool:
        if not self.enabled or not token or "." not in token:
            return False
        p_b64, _, s_b64 = token.partition(".")
        try:
            payload = base64.urlsafe_b64decode(p_b64.encode("ascii"))
            sig = base64.urlsafe_b64decode(s_b64.encode("ascii"))
        except Exception:
            return False
        expected = hmac.new(self._key(), payload, hashlib.sha256).digest()
        if not hmac.compare_digest(sig, expected):
            return False
        parts = payload.decode("ascii", errors="ignore").split(".")
        if len(parts) != 3 or parts[0] != "v1" or not parts[1].isdigit():
            return False
        return int(parts[1]) > int(now if now is not None else time.time())

    def is_authenticated(self, cookie_header: str) -> bool:
        if not self.enabled:
            return True
        if not cookie_header:
            return False
        jar = SimpleCookie()
        try:
            jar.load(cookie_header)
        except Exception:
            return False
        morsel = jar.get(COOKIE_NAME)
        return bool(morsel and self.verify_token(morsel.value))

    def cookie_header(self, token: str, secure: bool = False) -> str:
        parts = [f"{COOKIE_NAME}={token}", "Path=/", "HttpOnly", "SameSite=Lax", f"Max-Age={SESSION_TTL}"]
        if secure:
            parts.append("Secure")
        return "; ".join(parts)

    def clear_cookie_header(self, secure: bool = False) -> str:
        parts = [f"{COOKIE_NAME}=", "Path=/", "HttpOnly", "SameSite=Lax", "Max-Age=0"]
        if secure:
            parts.append("Secure")
        return "; ".join(parts)


LOGIN_HTML = b"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Sign in - PlayScope</title>
  <link rel="icon" href="/icon.svg" type="image/svg+xml">
  <script src="/appearance.js"></script>
  <link rel="stylesheet" href="/app.css">
  <style>
    body { display: grid; place-items: center; min-height: 100vh; margin: 0; padding: 1.5rem; }
    .login-card { width: min(360px, 100%); background: var(--panel); border: 1px solid var(--border); border-radius: 14px; padding: 1.5rem; }
    .login-card h1 { margin: 0 0 .35rem; font-size: 1.2rem; display: flex; align-items: center; gap: .5rem; }
    .login-card p { margin: 0 0 1rem; color: var(--muted); font-size: .9rem; }
    .login-card label { display: block; font-size: .85rem; margin-bottom: .4rem; }
    .login-card input { width: 100%; box-sizing: border-box; padding: .6rem .75rem; border-radius: 8px; border: 1px solid var(--border); background: var(--bg); color: var(--text); font: inherit; }
    .login-card button { margin-top: .9rem; width: 100%; padding: .65rem 1rem; border-radius: 8px; border: 0; background: var(--accent); color: #fff; font: inherit; font-weight: 600; cursor: pointer; }
    [data-ui="glass"] .login-card {
      background: var(--glass); border: 1px solid var(--glint); border-radius: 24px; box-shadow: var(--rim);
      backdrop-filter: blur(28px); --muted: var(--glass-muted);
    }
    [data-ui="glass"] .login-card input { border: 1px solid var(--glint); background: var(--frost); border-radius: 12px; }
    [data-ui="glass"] .login-card button { background: var(--text); color: var(--panel); border-radius: 999px; }
    .login-err { color: var(--bad, #e55353); font-size: .85rem; margin-top: .65rem; min-height: 1.2em; }
  </style>
</head>
<body>
  <main class="login-card">
    <h1><img src="/icon.svg" alt="" width="22" height="22">PlayScope</h1>
    <p>Enter the dashboard password to continue.</p>
    <form id="login-form">
      <label for="pw">Password</label>
      <input id="pw" name="password" type="password" autocomplete="current-password" required autofocus>
      <button type="submit">Sign in</button>
      <div class="login-err" id="err" role="alert"></div>
    </form>
  </main>
  <script>
    document.getElementById("login-form").addEventListener("submit", async (e) => {
      e.preventDefault();
      const err = document.getElementById("err");
      err.textContent = "";
      const password = document.getElementById("pw").value;
      const r = await fetch("/api/auth/login", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ password }),
      });
      if (r.ok) { location.href = "/"; return; }
      const body = await r.json().catch(() => ({}));
      err.textContent = body.error || "Incorrect password";
    });
  </script>
</body>
</html>
"""
