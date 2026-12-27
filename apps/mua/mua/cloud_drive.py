"""
Unity 7.8 Native Cloud Accounts & Drive Engine (Google Drive + Microsoft OneDrive)
Designed for normal users — 1-click browser sign-in with zero developer setup:
  - Browser OAuth 2.0 sign-in via `rclone authorize` (zero-config verified desktop client),
    or GNOME Online Accounts (GOA) live discovery, or optional custom OAuth PKCE.
  - Persistent encrypted/0600 token storage in ~/.config/unity-7.8/oauth-tokens.json
    with automatic refresh via ~/.config/unity-7.8/rclone.conf or OAuth2 refresh_token.
  - Native HTTPS REST clients for Google Drive API v3 and Microsoft Graph OneDrive API v1.0
    used directly by the native MUA Files app (`unity-cloud://gdrive/...`, `unity-cloud://onedrive/...`).
"""

from __future__ import annotations

import configparser
import dataclasses
import datetime
import json
import mimetypes
import os
import re
import shutil
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request
from typing import Callable, Dict, List, Optional, Tuple

CFG_DIR = os.path.join(os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config")), "unity-7.8")
CACHE_DIR = os.path.join(os.environ.get("XDG_CACHE_HOME", os.path.expanduser("~/.cache")), "unity-7.8", "cloud-cache")
TOKENS_PATH = os.path.join(CFG_DIR, "oauth-tokens.json")
ACCOUNTS_INI = os.path.join(CFG_DIR, "online-accounts.ini")
RCLONE_CONF = os.path.join(CFG_DIR, "rclone.conf")

GOOGLE_USERINFO_URL = "https://www.googleapis.com/oauth2/v2/userinfo"
GOOGLE_DRIVE_API = "https://www.googleapis.com/drive/v3"
GOOGLE_DRIVE_UPLOAD = "https://www.googleapis.com/upload/drive/v3/files"
GOOGLE_TOKEN_URL = "https://oauth2.googleapis.com/token"

MS_GRAPH_API = "https://graph.microsoft.com/v1.0"
MS_TOKEN_URL = "https://login.microsoftonline.com/common/oauth2/v2.0/token"

GOOGLE_EXPORT_MAP = {
    "application/vnd.google-apps.document": ("application/vnd.openxmlformats-officedocument.wordprocessingml.document", ".docx"),
    "application/vnd.google-apps.spreadsheet": ("application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", ".xlsx"),
    "application/vnd.google-apps.presentation": ("application/vnd.openxmlformats-officedocument.presentationml.presentation", ".pptx"),
    "application/vnd.google-apps.drawing": ("application/pdf", ".pdf"),
}


@dataclasses.dataclass
class CloudItem:
    item_id: str
    name: str
    is_dir: bool
    size: int = -1
    mime_type: str = ""
    modified_ts: int = 0
    web_url: str = ""
    provider: str = ""
    account_id: str = ""


def _save_private_json(path: str, data: dict):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = path + ".tmp"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2, sort_keys=True)
    os.chmod(tmp, 0o600)
    os.replace(tmp, path)


def load_tokens() -> Dict[str, dict]:
    if os.path.isfile(TOKENS_PATH):
        try:
            with open(TOKENS_PATH, "r", encoding="utf-8") as f:
                d = json.load(f)
                if isinstance(d, dict):
                    return d
        except Exception:
            pass
    return {}


def is_rclone_available() -> bool:
    return shutil.which("rclone") is not None


def install_rclone_helper(on_status: Optional[Callable[[str], None]] = None) -> Tuple[bool, str]:
    """Install rclone using the host distro's native package manager via MUA unity-sudo (or pkexec)."""
    if is_rclone_available():
        return True, "Cloud sign-in helper (rclone) is already installed."
    mua_sudo = "/opt/unity-7.8/bin/unity-sudo"
    if not os.path.isfile(mua_sudo):
        mua_sudo = shutil.which("unity-sudo") or ""
    elev = (
        [mua_sudo, "-t", "Cloud Drive Setup", "-m", "Authentication is required to install the cloud drive helper (rclone).", "--"]
        if mua_sudo
        else ["pkexec"]
    )
    cmd = None
    if shutil.which("apt-get"):
        cmd = elev + ["apt-get", "install", "-y", "rclone"]
    elif shutil.which("dnf"):
        cmd = elev + ["dnf", "install", "-y", "rclone"]
    elif shutil.which("pacman"):
        cmd = elev + ["pacman", "-S", "--noconfirm", "rclone"]
    elif shutil.which("zypper"):
        cmd = elev + ["zypper", "--non-interactive", "install", "rclone"]
    elif shutil.which("apk"):
        cmd = elev + ["apk", "add", "rclone"]
    if not cmd:
        return False, "No supported package manager found to install rclone."
    if on_status:
        on_status("Installing cloud sign-in helper (rclone)…")
    try:
        p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=180)
        if p.returncode == 0 and is_rclone_available():
            return True, "Cloud sign-in helper installed successfully."
        return False, (p.stdout or "Installation cancelled or failed.").strip()[-240:]
    except Exception as e:
        return False, str(e)


def _http_json(url: str, bearer: str, method: str = "GET", body: Optional[bytes] = None, content_type: str = "application/json", timeout: int = 20) -> dict:
    hdrs = {"Authorization": f"Bearer {bearer}", "Accept": "application/json", "User-Agent": "Unity-7.8-Files"}
    if body is not None:
        hdrs["Content-Type"] = content_type
    req = urllib.request.Request(url, data=body, headers=hdrs, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read().decode("utf-8", errors="ignore")
            return json.loads(raw) if raw.strip() else {}
    except urllib.error.HTTPError as e:
        raw = e.read().decode("utf-8", errors="ignore")
        raise RuntimeError(f"HTTP {e.code}: {raw[:240]}")


def _write_rclone_remote(remote_name: str, rclone_type: str, token_obj: dict):
    os.makedirs(CFG_DIR, exist_ok=True)
    cp = configparser.RawConfigParser()
    if os.path.isfile(RCLONE_CONF):
        cp.read(RCLONE_CONF, encoding="utf-8")
    cp[remote_name] = {
        "type": rclone_type,
        "token": json.dumps(token_obj, separators=(",", ":")),
    }
    if rclone_type == "drive":
        cp[remote_name]["scope"] = "drive"
    tmp = RCLONE_CONF + ".tmp"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        cp.write(f)
    os.chmod(tmp, 0o600)
    os.replace(tmp, RCLONE_CONF)


def _remove_rclone_remote(remote_name: str):
    if not os.path.isfile(RCLONE_CONF):
        return
    cp = configparser.RawConfigParser()
    cp.read(RCLONE_CONF, encoding="utf-8")
    if remote_name in cp:
        cp.remove_section(remote_name)
        tmp = RCLONE_CONF + ".tmp"
        fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            cp.write(f)
        os.chmod(tmp, 0o600)
        os.replace(tmp, RCLONE_CONF)


def _register_files_drive(account_id: str, display_name: str, provider: str):
    """Add/update ~/.config/unity-7.8/online-accounts.ini with native unity-cloud:// URI."""
    os.makedirs(CFG_DIR, exist_ok=True)
    cp = configparser.ConfigParser()
    if os.path.isfile(ACCOUNTS_INI):
        cp.read(ACCOUNTS_INI, encoding="utf-8")
    sec = re.sub(r"[^a-zA-Z0-9_-]+", "_", account_id)
    scheme_prov = "gdrive" if provider == "google" else "onedrive"
    label = f"Google Drive ({display_name})" if provider == "google" else f"OneDrive ({display_name})"
    cp[sec] = {
        "Name": label,
        "Provider": provider,
        "AccountId": account_id,
        "Uri": f"unity-cloud://{scheme_prov}/{account_id}/root",
        "FilesEnabled": "true",
    }
    with open(ACCOUNTS_INI, "w", encoding="utf-8") as f:
        cp.write(f)


def sign_in_normal_user(provider: str, on_status: Optional[Callable[[str], None]] = None, timeout_sec: int = 240) -> Tuple[bool, str]:
    """
    Zero-config normal-user browser sign-in for Google Drive or Microsoft OneDrive.
    Opens the user's web browser to the official Google / Microsoft sign-in page,
    captures the OAuth token automatically upon completion, and mounts the drive in MUA Files.
    """
    if provider not in ("google", "microsoft"):
        return False, f"Unsupported provider: {provider}"
    if not is_rclone_available():
        return False, "RCLONE_MISSING"

    rclone_type = "drive" if provider == "google" else "onedrive"
    if on_status:
        label = "Google" if provider == "google" else "Microsoft"
        on_status(f"Opening your web browser for {label} sign-in… Complete sign-in and click Allow.")

    try:
        proc = subprocess.Popen(
            ["rclone", "authorize", rclone_type],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        out, _ = proc.communicate(timeout=timeout_sec)
    except subprocess.TimeoutExpired:
        try:
            proc.kill()
        except Exception:
            pass
        return False, "Browser sign-in timed out. Please try again."
    except Exception as e:
        return False, f"Could not launch browser sign-in: {e}"

    if proc.returncode != 0:
        return False, (out or "Sign-in was cancelled.").strip()[-260:]

    # Extract JSON token emitted by rclone authorize between ---> and <---End paste
    m = re.search(r"--->\s*(\{.*?\})\s*<---", out, re.DOTALL)
    if not m:
        m = re.search(r'(\{"access_token"\s*:.*?\})', out, re.DOTALL)
    if not m:
        return False, "Sign-in completed but no OAuth token was returned."

    try:
        tok = json.loads(m.group(1))
    except Exception as e:
        return False, f"Invalid token JSON: {e}"

    access_token = tok.get("access_token", "")
    if not access_token:
        return False, "Returned token did not include an access_token."

    if on_status:
        on_status("Fetching account profile and connecting cloud drive…")

    email, name = "", ""
    try:
        if provider == "google":
            info = _http_json(GOOGLE_USERINFO_URL, access_token)
            email = info.get("email", "")
            name = info.get("name", "") or email
        else:
            info = _http_json(f"{MS_GRAPH_API}/me", access_token)
            email = info.get("mail") or info.get("userPrincipalName") or ""
            name = info.get("displayName") or email
    except Exception:
        pass

    acct_slug = re.sub(r"[^a-zA-Z0-9._@-]+", "_", email or f"user_{int(time.time())}")
    account_id = f"{provider}:{acct_slug}"
    remote_name = re.sub(r"[^a-zA-Z0-9_-]+", "_", account_id)

    _write_rclone_remote(remote_name, rclone_type, tok)

    # Parse expiry if ISO string
    expires_at = int(time.time()) + 3300
    exp_str = tok.get("expiry", "")
    if exp_str:
        try:
            dt = datetime.datetime.fromisoformat(exp_str.replace("Z", "+00:00"))
            expires_at = int(dt.timestamp())
        except Exception:
            pass

    tokens = load_tokens()
    tokens[account_id] = {
        "provider": provider,
        "auth_method": "rclone_browser_oauth",
        "rclone_remote": remote_name,
        "rclone_type": rclone_type,
        "email": email or acct_slug,
        "display_name": name or email or f"{provider.title()} Account",
        "access_token": access_token,
        "refresh_token": tok.get("refresh_token", ""),
        "expires_at": expires_at,
        "updated_at": int(time.time()),
    }
    _save_private_json(TOKENS_PATH, tokens)
    _register_files_drive(account_id, email or name or provider.title(), provider)
    return True, email or name or account_id


def remove_cloud_account(account_id: str):
    tokens = load_tokens()
    rec = tokens.pop(account_id, None)
    if rec is not None:
        _save_private_json(TOKENS_PATH, tokens)
        if rec.get("rclone_remote"):
            _remove_rclone_remote(rec["rclone_remote"])
    if os.path.isfile(ACCOUNTS_INI):
        cp = configparser.ConfigParser()
        cp.read(ACCOUNTS_INI, encoding="utf-8")
        sec = re.sub(r"[^a-zA-Z0-9_-]+", "_", account_id)
        if sec in cp:
            cp.remove_section(sec)
            with open(ACCOUNTS_INI, "w", encoding="utf-8") as f:
                cp.write(f)


def get_valid_access_token(account_id: str) -> Tuple[str, dict]:
    """Return a fresh OAuth access token for account_id, refreshing automatically if expired."""
    tokens = load_tokens()
    rec = tokens.get(account_id)
    if not rec:
        raise RuntimeError(f"Cloud account '{account_id}' is not signed in. Please sign in via System Settings → Online Accounts.")

    now = int(time.time())
    if rec.get("access_token") and int(rec.get("expires_at", 0)) > now + 90:
        return rec["access_token"], rec

    # Refresh via rclone.conf if managed by rclone_browser_oauth
    remote = rec.get("rclone_remote")
    if remote and is_rclone_available() and os.path.isfile(RCLONE_CONF):
        try:
            subprocess.run(
                ["rclone", "--config", RCLONE_CONF, "about", f"{remote}:"],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=20,
            )
            cp = configparser.RawConfigParser()
            cp.read(RCLONE_CONF, encoding="utf-8")
            if remote in cp and "token" in cp[remote]:
                tok = json.loads(cp[remote]["token"])
                if tok.get("access_token"):
                    rec["access_token"] = tok["access_token"]
                    if tok.get("refresh_token"):
                        rec["refresh_token"] = tok["refresh_token"]
                    exp_str = tok.get("expiry", "")
                    if exp_str:
                        try:
                            rec["expires_at"] = int(datetime.datetime.fromisoformat(exp_str.replace("Z", "+00:00")).timestamp())
                        except Exception:
                            rec["expires_at"] = now + 3300
                    else:
                        rec["expires_at"] = now + 3300
                    tokens[account_id] = rec
                    _save_private_json(TOKENS_PATH, tokens)
                    return rec["access_token"], rec
        except Exception:
            pass

    # Fallback: direct OAuth2 refresh_token grant (for custom client_id accounts)
    if rec.get("refresh_token") and rec.get("client_id"):
        url = GOOGLE_TOKEN_URL if rec.get("provider") == "google" else MS_TOKEN_URL
        form = {
            "client_id": rec["client_id"],
            "refresh_token": rec["refresh_token"],
            "grant_type": "refresh_token",
        }
        body = urllib.parse.urlencode(form).encode("utf-8")
        req = urllib.request.Request(url, data=body, headers={"Content-Type": "application/x-www-form-urlencoded", "Accept": "application/json"}, method="POST")
        with urllib.request.urlopen(req, timeout=15) as resp:
            tok = json.loads(resp.read().decode("utf-8", errors="ignore"))
        if tok.get("access_token"):
            rec["access_token"] = tok["access_token"]
            rec["expires_at"] = now + int(tok.get("expires_in", 3500))
            if tok.get("refresh_token"):
                rec["refresh_token"] = tok["refresh_token"]
            tokens[account_id] = rec
            _save_private_json(TOKENS_PATH, tokens)
            return rec["access_token"], rec

    if rec.get("access_token"):
        return rec["access_token"], rec
    raise RuntimeError("Session expired. Please re-sign in via System Settings → Online Accounts.")


def parse_cloud_uri(uri: str) -> Optional[Tuple[str, str, str]]:
    """Parse unity-cloud://<gdrive|onedrive>/<account_id>/<folder_id> -> (provider, account_id, folder_id)."""
    if not uri or not uri.startswith("unity-cloud://"):
        return None
    rest = uri[len("unity-cloud://"):]
    parts = rest.split("/", 2)
    if len(parts) < 2:
        return None
    prov = "google" if parts[0] in ("gdrive", "google") else "microsoft"
    account_id = urllib.parse.unquote(parts[1])
    folder_id = urllib.parse.unquote(parts[2]) if len(parts) >= 3 and parts[2] else "root"
    return prov, account_id, folder_id


def make_cloud_uri(provider: str, account_id: str, folder_id: str = "root") -> str:
    p = "gdrive" if provider in ("google", "gdrive") else "onedrive"
    return f"unity-cloud://{p}/{urllib.parse.quote(account_id, safe=':@._-')}/{urllib.parse.quote(folder_id or 'root', safe='')}"


def _parse_iso_ts(val: str) -> int:
    if not val:
        return 0
    try:
        return int(datetime.datetime.fromisoformat(val.replace("Z", "+00:00")).timestamp())
    except Exception:
        return 0


# ── Native Google Drive API v3 & Microsoft Graph OneDrive API v1.0 ────────────

def list_folder(account_id: str, folder_id: str = "root") -> List[CloudItem]:
    token, rec = get_valid_access_token(account_id)
    prov = rec.get("provider", "google")
    items: List[CloudItem] = []

    if prov == "google":
        q = f"'{folder_id}' in parents and trashed = false"
        params = urllib.parse.urlencode({
            "q": q,
            "fields": "files(id,name,mimeType,size,modifiedTime,webViewLink)",
            "pageSize": "200",
            "orderBy": "folder,name_natural",
        })
        data = _http_json(f"{GOOGLE_DRIVE_API}/files?{params}", token)
        for f in data.get("files", []):
            mt = f.get("mimeType", "")
            is_dir = mt == "application/vnd.google-apps.folder"
            sz = -1 if is_dir else int(f.get("size", 0) or 0)
            items.append(
                CloudItem(
                    item_id=f["id"],
                    name=f.get("name", "Untitled"),
                    is_dir=is_dir,
                    size=sz,
                    mime_type=mt,
                    modified_ts=_parse_iso_ts(f.get("modifiedTime", "")),
                    web_url=f.get("webViewLink", ""),
                    provider="google",
                    account_id=account_id,
                )
            )
    else:
        if folder_id in ("", "root"):
            url = f"{MS_GRAPH_API}/me/drive/root/children?$top=200&$select=id,name,size,file,folder,lastModifiedDateTime,webUrl"
        else:
            url = f"{MS_GRAPH_API}/me/drive/items/{urllib.parse.quote(folder_id)}/children?$top=200&$select=id,name,size,file,folder,lastModifiedDateTime,webUrl"
        data = _http_json(url, token)
        for f in data.get("value", []):
            is_dir = "folder" in f
            mt = (f.get("file") or {}).get("mimeType", "")
            sz = -1 if is_dir else int(f.get("size", 0) or 0)
            items.append(
                CloudItem(
                    item_id=f["id"],
                    name=f.get("name", "Untitled"),
                    is_dir=is_dir,
                    size=sz,
                    mime_type=mt,
                    modified_ts=_parse_iso_ts(f.get("lastModifiedDateTime", "")),
                    web_url=f.get("webUrl", ""),
                    provider="microsoft",
                    account_id=account_id,
                )
            )
    return items


def download_item(account_id: str, item: CloudItem, dest_path: Optional[str] = None) -> str:
    """Download a cloud file to local cache (or dest_path) and return the local file path."""
    token, rec = get_valid_access_token(account_id)
    prov = rec.get("provider", "google")
    safe_acc = re.sub(r"[^a-zA-Z0-9._-]+", "_", account_id)

    fname = item.name
    if prov == "google" and item.mime_type in GOOGLE_EXPORT_MAP:
        export_mime, ext = GOOGLE_EXPORT_MAP[item.mime_type]
        if not fname.lower().endswith(ext):
            fname += ext
        url = f"{GOOGLE_DRIVE_API}/files/{urllib.parse.quote(item.item_id)}/export?mimeType={urllib.parse.quote(export_mime)}"
    elif prov == "google":
        url = f"{GOOGLE_DRIVE_API}/files/{urllib.parse.quote(item.item_id)}?alt=media"
    else:
        url = f"{MS_GRAPH_API}/me/drive/items/{urllib.parse.quote(item.item_id)}/content"

    if not dest_path:
        target_dir = os.path.join(CACHE_DIR, safe_acc, re.sub(r"[^a-zA-Z0-9._-]+", "_", item.item_id))
        os.makedirs(target_dir, exist_ok=True)
        dest_path = os.path.join(target_dir, fname)

    req = urllib.request.Request(url, headers={"Authorization": f"Bearer {token}", "User-Agent": "Unity-7.8-Files"})
    with urllib.request.urlopen(req, timeout=60) as resp, open(dest_path, "wb") as out:
        shutil.copyfileobj(resp, out, length=65536)
    return dest_path


def upload_file(account_id: str, folder_id: str, local_path: str) -> dict:
    token, rec = get_valid_access_token(account_id)
    prov = rec.get("provider", "google")
    fname = os.path.basename(local_path)
    mime = mimetypes.guess_type(fname)[0] or "application/octet-stream"
    with open(local_path, "rb") as f:
        content = f.read()

    if prov == "google":
        boundary = "unity78cloudboundary987654"
        meta = json.dumps({"name": fname, "parents": [folder_id or "root"]}).encode("utf-8")
        body = (
            f"--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n".encode("utf-8")
            + meta
            + f"\r\n--{boundary}\r\nContent-Type: {mime}\r\n\r\n".encode("utf-8")
            + content
            + f"\r\n--{boundary}--\r\n".encode("utf-8")
        )
        return _http_json(
            f"{GOOGLE_DRIVE_UPLOAD}?uploadType=multipart",
            token,
            method="POST",
            body=body,
            content_type=f"multipart/related; boundary={boundary}",
            timeout=90,
        )
    else:
        if folder_id in ("", "root"):
            url = f"{MS_GRAPH_API}/me/drive/root:/{urllib.parse.quote(fname)}:/content"
        else:
            url = f"{MS_GRAPH_API}/me/drive/items/{urllib.parse.quote(folder_id)}:/{urllib.parse.quote(fname)}:/content"
        return _http_json(url, token, method="PUT", body=content, content_type=mime, timeout=90)


def create_folder(account_id: str, parent_id: str, name: str) -> dict:
    token, rec = get_valid_access_token(account_id)
    prov = rec.get("provider", "google")
    if prov == "google":
        body = json.dumps({
            "name": name,
            "mimeType": "application/vnd.google-apps.folder",
            "parents": [parent_id or "root"],
        }).encode("utf-8")
        return _http_json(f"{GOOGLE_DRIVE_API}/files", token, method="POST", body=body)
    else:
        url = f"{MS_GRAPH_API}/me/drive/root/children" if parent_id in ("", "root") else f"{MS_GRAPH_API}/me/drive/items/{urllib.parse.quote(parent_id)}/children"
        body = json.dumps({"name": name, "folder": {}, "@microsoft.graph.conflictBehavior": "rename"}).encode("utf-8")
        return _http_json(url, token, method="POST", body=body)


def rename_item(account_id: str, item_id: str, new_name: str) -> dict:
    token, rec = get_valid_access_token(account_id)
    prov = rec.get("provider", "google")
    body = json.dumps({"name": new_name}).encode("utf-8")
    if prov == "google":
        return _http_json(f"{GOOGLE_DRIVE_API}/files/{urllib.parse.quote(item_id)}", token, method="PATCH", body=body)
    return _http_json(f"{MS_GRAPH_API}/me/drive/items/{urllib.parse.quote(item_id)}", token, method="PATCH", body=body)


def delete_item(account_id: str, item_id: str) -> dict:
    token, rec = get_valid_access_token(account_id)
    prov = rec.get("provider", "google")
    if prov == "google":
        body = json.dumps({"trashed": True}).encode("utf-8")
        return _http_json(f"{GOOGLE_DRIVE_API}/files/{urllib.parse.quote(item_id)}", token, method="PATCH", body=body)
    return _http_json(f"{MS_GRAPH_API}/me/drive/items/{urllib.parse.quote(item_id)}", token, method="DELETE")
