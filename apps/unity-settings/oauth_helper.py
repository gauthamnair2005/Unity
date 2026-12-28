"""
Unity 7.8.1 Online Accounts OAuth 2.0 & 2FA Authentication Helper
Supports real standards-compliant authentication flows:
  1. Google OAuth 2.0 (Browser PKCE S256 + Localhost Loopback Callback)
  2. Microsoft Account OAuth 2.0 & 2FA:
       - Interactive Browser PKCE (supports Microsoft Authenticator, Passkeys, SMS/TOTP 2FA)
       - Device Code 2FA Flow (login.microsoftonline.com/common/oauth2/v2.0/devicecode)
  3. GitHub OAuth 2.0 + 2FA Device Code Flow
  4. Nextcloud Login Flow v2 (Browser 2FA / App Password auto-provisioning)
  5. GNOME Online Accounts (org.gnome.OnlineAccounts D-Bus) live discovery if running
All tokens are stored locally with strict 0600 permissions in ~/.config/unity-7.8/oauth-tokens.json
and synced cleanly with ~/.config/unity-7.8/online-accounts.ini for MUA Files.
"""

import base64
import configparser
import hashlib
import http.server
import json
import os
import re
import secrets
import socket
import subprocess
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import webbrowser

CFG_DIR = os.path.join(os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config")), "unity-7.8")
TOKENS_PATH = os.path.join(CFG_DIR, "oauth-tokens.json")
CLIENTS_PATH = os.path.join(CFG_DIR, "oauth-clients.json")
ACCOUNTS_INI = os.path.join(CFG_DIR, "online-accounts.ini")

GOOGLE_AUTH_URL = "https://accounts.google.com/o/oauth2/v2/auth"
GOOGLE_TOKEN_URL = "https://oauth2.googleapis.com/token"
GOOGLE_USERINFO_URL = "https://www.googleapis.com/oauth2/v2/userinfo"
GOOGLE_SCOPES = "openid email profile https://www.googleapis.com/auth/drive.readonly https://www.googleapis.com/auth/gmail.modify https://www.googleapis.com/auth/calendar"

MS_AUTH_URL = "https://login.microsoftonline.com/common/oauth2/v2.0/authorize"
MS_TOKEN_URL = "https://login.microsoftonline.com/common/oauth2/v2.0/token"
MS_DEVICE_URL = "https://login.microsoftonline.com/common/oauth2/v2.0/devicecode"
MS_GRAPH_ME = "https://graph.microsoft.com/v1.0/me"
MS_SCOPES = "openid profile email offline_access User.Read Files.ReadWrite Mail.ReadWrite Mail.Send Calendars.ReadWrite"

GITHUB_DEVICE_URL = "https://github.com/login/device/code"
GITHUB_TOKEN_URL = "https://github.com/login/oauth/access_token"
GITHUB_USER_URL = "https://api.github.com/user"


def _ensure_private_json(path, data):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = path + ".tmp"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2, sort_keys=True)
    os.chmod(tmp, 0o600)
    os.replace(tmp, path)


def load_json_dict(path):
    if os.path.isfile(path):
        try:
            with open(path, "r", encoding="utf-8") as f:
                d = json.load(f)
                if isinstance(d, dict):
                    return d
        except Exception:
            pass
    return {}


def load_oauth_clients():
    return load_json_dict(CLIENTS_PATH)


def save_oauth_client(provider, client_id, client_secret=""):
    clients = load_oauth_clients()
    clients[provider] = {"client_id": client_id.strip(), "client_secret": client_secret.strip()}
    _ensure_private_json(CLIENTS_PATH, clients)


def load_oauth_tokens():
    return load_json_dict(TOKENS_PATH)


def save_oauth_account(account_id, record, files_uri=None):
    tokens = load_oauth_tokens()
    tokens[account_id] = record
    _ensure_private_json(TOKENS_PATH, tokens)
    if files_uri:
        os.makedirs(os.path.dirname(ACCOUNTS_INI), exist_ok=True)
        cp = configparser.ConfigParser()
        if os.path.isfile(ACCOUNTS_INI):
            cp.read(ACCOUNTS_INI, encoding="utf-8")
        sec = re.sub(r"[^a-zA-Z0-9_-]+", "_", account_id)
        cp[sec] = {
            "Name": record.get("display_name") or record.get("email") or account_id,
            "Provider": record.get("provider", "oauth"),
            "Uri": files_uri,
            "FilesEnabled": "true",
        }
        with open(ACCOUNTS_INI, "w", encoding="utf-8") as f:
            cp.write(f)


def remove_oauth_account(account_id):
    try:
        from mua import cloud_drive
        cloud_drive.remove_cloud_account(account_id)
        return
    except Exception:
        pass
    tokens = load_oauth_tokens()
    if account_id in tokens:
        del tokens[account_id]
        _ensure_private_json(TOKENS_PATH, tokens)
    if os.path.isfile(ACCOUNTS_INI):
        cp = configparser.ConfigParser()
        cp.read(ACCOUNTS_INI, encoding="utf-8")
        sec = re.sub(r"[^a-zA-Z0-9_-]+", "_", account_id)
        if sec in cp:
            cp.remove_section(sec)
            with open(ACCOUNTS_INI, "w", encoding="utf-8") as f:
                cp.write(f)


def _pkce_pair():
    verifier = base64.urlsafe_b64encode(secrets.token_bytes(32)).rstrip(b"=").decode("ascii")
    digest = hashlib.sha256(verifier.encode("ascii")).digest()
    challenge = base64.urlsafe_b64encode(digest).rstrip(b"=").decode("ascii")
    return verifier, challenge


def _free_port():
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def _http_post_form(url, data, headers=None, timeout=15):
    body = urllib.parse.urlencode(data).encode("utf-8")
    hdrs = {"Content-Type": "application/x-www-form-urlencoded", "Accept": "application/json"}
    if headers:
        hdrs.update(headers)
    req = urllib.request.Request(url, data=body, headers=hdrs, method="POST")
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            return resp.status, json.loads(resp.read().decode("utf-8", errors="ignore"))
    except urllib.error.HTTPError as e:
        raw = e.read().decode("utf-8", errors="ignore")
        try:
            return e.code, json.loads(raw)
        except Exception:
            return e.code, {"error": f"HTTP {e.code}", "error_description": raw[:240]}


def _http_get_json(url, bearer=None, headers=None, timeout=12):
    hdrs = {"Accept": "application/json", "User-Agent": "Unity-7.8-OnlineAccounts"}
    if bearer:
        hdrs["Authorization"] = f"Bearer {bearer}"
    if headers:
        hdrs.update(headers)
    req = urllib.request.Request(url, headers=hdrs, method="GET")
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read().decode("utf-8", errors="ignore"))


def _open_browser(url):
    try:
        subprocess.Popen(["xdg-open", url], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        return
    except Exception:
        pass
    try:
        webbrowser.open(url)
    except Exception:
        pass


def run_browser_pkce_oauth(provider, client_id, client_secret="", on_status=None, timeout_sec=180):
    """
    Execute a full real Browser OAuth 2.0 + PKCE (S256) flow with localhost loopback callback.
    Works for both Google OAuth 2.0 and Microsoft OAuth 2.0 / 2FA (Authenticator/Passkey/TOTP).
    """
    if not client_id or not client_id.strip():
        return False, "Client ID is required for direct OAuth 2.0 sign-in."

    port = _free_port()
    redirect_uri = f"http://127.0.0.1:{port}/callback"
    verifier, challenge = _pkce_pair()
    state = secrets.token_urlsafe(16)
    result_holder = {"code": None, "error": None}
    done_ev = threading.Event()

    class CallbackHandler(http.server.BaseHTTPRequestHandler):
        def log_message(self, fmt, *args):
            pass

        def do_GET(self):
            parsed = urllib.parse.urlparse(self.path)
            qs = urllib.parse.parse_qs(parsed.query)
            if qs.get("state", [None])[0] != state:
                result_holder["error"] = "OAuth state mismatch"
                html = "<h2>Sign-in verification failed (state mismatch).</h2>"
            elif "error" in qs:
                result_holder["error"] = qs.get("error_description", qs["error"])[0]
                html = f"<h2>Sign-in cancelled: {result_holder['error']}</h2>"
            elif "code" in qs:
                result_holder["code"] = qs["code"][0]
                html = (
                    "<html><body style='background:#18141c;color:#fff;font-family:Ubuntu,sans-serif;"
                    "display:flex;align-items:center;justify-content:center;height:90vh;text-align:center'>"
                    "<div><h2>Signed in to Unity 7.8.1</h2>"
                    "<p>Authentication complete. You may close this browser tab and return to System Settings.</p>"
                    "</div></body></html>"
                )
            else:
                result_holder["error"] = "Missing authorization code"
                html = "<h2>Missing authorization code.</h2>"
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.end_headers()
            self.wfile.write(html.encode("utf-8"))
            done_ev.set()

    httpd = http.server.HTTPServer(("127.0.0.1", port), CallbackHandler)
    httpd.timeout = 1.0

    if provider == "google":
        auth_base, token_url, scopes = GOOGLE_AUTH_URL, GOOGLE_TOKEN_URL, GOOGLE_SCOPES
        params = {
            "client_id": client_id.strip(),
            "redirect_uri": redirect_uri,
            "response_type": "code",
            "scope": scopes,
            "code_challenge": challenge,
            "code_challenge_method": "S256",
            "access_type": "offline",
            "prompt": "consent select_account",
            "state": state,
        }
    elif provider == "microsoft":
        auth_base, token_url, scopes = MS_AUTH_URL, MS_TOKEN_URL, MS_SCOPES
        params = {
            "client_id": client_id.strip(),
            "redirect_uri": redirect_uri,
            "response_type": "code",
            "scope": scopes,
            "code_challenge": challenge,
            "code_challenge_method": "S256",
            "prompt": "select_account",
            "state": state,
        }
    else:
        httpd.server_close()
        return False, f"Unsupported OAuth provider: {provider}"

    auth_url = auth_base + "?" + urllib.parse.urlencode(params)
    if on_status:
        on_status("Opening browser for secure OAuth 2.0 / 2FA sign-in…")
    _open_browser(auth_url)

    deadline = time.monotonic() + timeout_sec
    while not done_ev.is_set() and time.monotonic() < deadline:
        httpd.handle_request()
    httpd.server_close()

    if result_holder["error"]:
        return False, str(result_holder["error"])
    if not result_holder["code"]:
        return False, "Sign-in timed out waiting for browser callback."

    if on_status:
        on_status("Exchanging OAuth authorization code for tokens…")

    form = {
        "client_id": client_id.strip(),
        "code": result_holder["code"],
        "code_verifier": verifier,
        "grant_type": "authorization_code",
        "redirect_uri": redirect_uri,
    }
    if client_secret and client_secret.strip():
        form["client_secret"] = client_secret.strip()

    status, tok = _http_post_form(token_url, form)
    if status >= 400 or "access_token" not in tok:
        err = tok.get("error_description") or tok.get("error") or f"Token exchange failed ({status})"
        return False, str(err)

    access_token = tok["access_token"]
    email, name = "", ""
    try:
        if provider == "google":
            info = _http_get_json(GOOGLE_USERINFO_URL, bearer=access_token)
            email = info.get("email", "")
            name = info.get("name", "") or email
        else:
            info = _http_get_json(MS_GRAPH_ME, bearer=access_token)
            email = info.get("mail") or info.get("userPrincipalName") or ""
            name = info.get("displayName") or email
    except Exception:
        name = f"{provider.title()} Account"

    acc_id = f"{provider}:{email or secrets.token_hex(4)}"
    scheme_prov = "gdrive" if provider == "google" else "onedrive"
    files_uri = f"unity-cloud://{scheme_prov}/{acc_id}/root"
    record = {
        "provider": provider,
        "auth_method": "oauth2-pkce-2fa",
        "client_id": client_id.strip(),
        "email": email,
        "display_name": f"{'Google Drive' if provider == 'google' else 'OneDrive'} ({email or name})",
        "name": name,
        "access_token": access_token,
        "refresh_token": tok.get("refresh_token", ""),
        "scope": tok.get("scope", scopes),
        "expires_at": int(time.time()) + int(tok.get("expires_in", 3600)),
        "connected_at": int(time.time()),
    }
    save_oauth_client(provider, client_id, client_secret)
    save_oauth_account(acc_id, record, files_uri=files_uri)
    return True, record["display_name"]


def start_device_code_2fa(provider, client_id):
    """
    Step 1 of Microsoft / GitHub Device Code 2FA OAuth 2.0 flow.
    Returns (ok, payload_dict_or_error_str).
    """
    if not client_id or not client_id.strip():
        return False, "Client ID is required for Device Code 2FA."
    if provider == "microsoft":
        st, data = _http_post_form(MS_DEVICE_URL, {"client_id": client_id.strip(), "scope": MS_SCOPES})
    elif provider == "github":
        st, data = _http_post_form(GITHUB_DEVICE_URL, {"client_id": client_id.strip(), "scope": "read:user user:email"})
    else:
        return False, f"Device code flow not supported for {provider}"
    if st >= 400 or "device_code" not in data:
        return False, str(data.get("error_description") or data.get("error") or f"HTTP {st}")
    return True, data


def poll_device_code_2fa(provider, client_id, device_data, cancel_event=None):
    """Step 2 of Microsoft / GitHub Device Code 2FA flow: polls until approved or expired."""
    interval = max(3, int(device_data.get("interval", 5)))
    expires_at = time.monotonic() + int(device_data.get("expires_in", 600))
    dcode = device_data["device_code"]

    while time.monotonic() < expires_at:
        if cancel_event and cancel_event.is_set():
            return False, "Cancelled"
        time.sleep(interval)
        if cancel_event and cancel_event.is_set():
            return False, "Cancelled"

        if provider == "microsoft":
            st, tok = _http_post_form(MS_TOKEN_URL, {
                "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
                "client_id": client_id.strip(),
                "device_code": dcode,
            })
        else:
            st, tok = _http_post_form(GITHUB_TOKEN_URL, {
                "client_id": client_id.strip(),
                "device_code": dcode,
                "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
            })

        if "access_token" in tok:
            access_token = tok["access_token"]
            email, name, files_uri = "", "", None
            try:
                if provider == "microsoft":
                    info = _http_get_json(MS_GRAPH_ME, bearer=access_token)
                    email = info.get("mail") or info.get("userPrincipalName") or ""
                    name = info.get("displayName") or email
                    files_uri = f"onedrive://{email}/" if email else None
                else:
                    info = _http_get_json(GITHUB_USER_URL, bearer=access_token)
                    email = info.get("email") or info.get("login") or ""
                    name = info.get("name") or info.get("login") or email
            except Exception:
                name = f"{provider.title()} Account"

            acc_id = f"{provider}:{email or secrets.token_hex(4)}"
            record = {
                "provider": provider,
                "auth_method": "oauth2-device-2fa",
                "email": email,
                "display_name": f"{provider.title()} 2FA ({email or name})",
                "name": name,
                "access_token": access_token,
                "refresh_token": tok.get("refresh_token", ""),
                "expires_at": int(time.time()) + int(tok.get("expires_in", 3600)),
                "connected_at": int(time.time()),
            }
            save_oauth_client(provider, client_id)
            save_oauth_account(acc_id, record, files_uri=files_uri)
            return True, record["display_name"]

        err = tok.get("error", "")
        if err == "authorization_pending":
            continue
        if err == "slow_down":
            interval += 3
            continue
        return False, str(tok.get("error_description") or err or f"HTTP {st}")

    return False, "Device code expired before sign-in was approved."


def run_nextcloud_login_v2(server_url, on_status=None, timeout_sec=180):
    """Real Nextcloud Login Flow v2 (supports Nextcloud TOTP/WebAuthn 2FA in browser)."""
    base = server_url.strip().rstrip("/")
    if not base.startswith(("http://", "https://")):
        base = "https://" + base
    req = urllib.request.Request(
        base + "/index.php/login/v2",
        data=b"",
        headers={"User-Agent": "Unity 7.8.1 Online Accounts", "Accept": "application/json"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=12) as resp:
            init = json.loads(resp.read().decode("utf-8", errors="ignore"))
    except Exception as e:
        return False, f"Could not reach Nextcloud Login Flow v2: {e}"

    login_url = init.get("login")
    poll = init.get("poll") or {}
    poll_ep = poll.get("endpoint")
    poll_tok = poll.get("token")
    if not login_url or not poll_ep or not poll_tok:
        return False, "Invalid Nextcloud Login v2 response."

    if on_status:
        on_status("Opening Nextcloud browser login (2FA supported)…")
    _open_browser(login_url)

    deadline = time.monotonic() + timeout_sec
    while time.monotonic() < deadline:
        time.sleep(2.5)
        st, res = _http_post_form(poll_ep, {"token": poll_tok})
        if st == 200 and "appPassword" in res:
            user = res.get("loginName", "user")
            srv = res.get("server", base).rstrip("/")
            dav_uri = re.sub(r"^https?://", "davs://", srv) + f"/remote.php/dav/files/{urllib.parse.quote(user)}/"
            acc_id = f"nextcloud:{user}@{urllib.parse.urlparse(srv).hostname}"
            record = {
                "provider": "nextcloud",
                "auth_method": "login-flow-v2-2fa",
                "email": user,
                "display_name": f"Nextcloud ({user})",
                "server": srv,
                "app_password": res.get("appPassword", ""),
                "connected_at": int(time.time()),
            }
            save_oauth_account(acc_id, record, files_uri=dav_uri)
            return True, record["display_name"]
        if st not in (404, 429):
            return False, f"Nextcloud poll failed (HTTP {st})"
    return False, "Nextcloud sign-in timed out."


def list_goa_accounts():
    """Query org.gnome.OnlineAccounts over session D-Bus if goa-daemon is installed/active."""
    results = []
    try:
        from gi.repository import Gio
        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        res = bus.call_sync(
            "org.gnome.OnlineAccounts",
            "/org/gnome/OnlineAccounts",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            None,
            None,
            Gio.DBusCallFlags.NO_AUTO_START,
            800,
            None,
        )
        objs = res.unpack()[0]
        for path, ifaces in objs.items():
            acc = ifaces.get("org.gnome.OnlineAccounts.Account")
            if acc:
                results.append({
                    "id": path,
                    "provider": str(acc.get("ProviderName") or acc.get("ProviderType") or "GOA"),
                    "identity": str(acc.get("PresentationIdentity") or acc.get("Identity") or ""),
                    "attention": bool(acc.get("AttentionNeeded", False)),
                })
    except Exception:
        pass
    return results
