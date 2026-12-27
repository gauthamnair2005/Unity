"""
Unity 7.8 MUA Software Center — Package-Manager-Independent Backend Engine.

Automatically detects the host distribution and available package managers:
  - Universal (when present): Flatpak (default priority), Snap
  - Debian / Ubuntu / Mint / Pop!_OS: APT + dpkg (with DEP-11 AppStream catalog)
  - Fedora / RHEL / Rocky / Alma / CentOS: DNF / DNF5 + RPM
  - Arch / Manjaro / EndeavourOS: Pacman
  - openSUSE: Zypper + RPM
  - Alpine: APK

All backends implement the same PackageBackend interface so the GNOME Software 3.x
MUA UI stays completely distro-agnostic while exposing per-source switching.
"""

from __future__ import annotations

import glob
import gzip
import os
import re
import shutil
import subprocess
import threading
import xml.etree.ElementTree as ET
from dataclasses import dataclass, field
from typing import Callable, Dict, List, Optional, Tuple

try:
    import yaml

    _YAML_LOADER = getattr(yaml, "CSafeLoader", yaml.SafeLoader)
except Exception:
    yaml = None
    _YAML_LOADER = None


# GNOME Software 3.x standard categories (id, display title, icon, accent rgb)
CATEGORIES: List[Tuple[str, str, str, str]] = [
    ("audio-video", "Audio & Video", "applications-multimedia-symbolic", "#c0392b"),
    ("communication", "Communication & News", "mail-unread-symbolic", "#2980b9"),
    ("productivity", "Productivity", "x-office-document-symbolic", "#27ae60"),
    ("games", "Games", "applications-games-symbolic", "#8e44ad"),
    ("graphics", "Graphics & Photography", "applications-graphics-symbolic", "#d35400"),
    ("development", "Developer Tools", "applications-engineering-symbolic", "#16a085"),
    ("education", "Education & Science", "applications-science-symbolic", "#2c3e50"),
    ("utilities", "Utilities", "applications-utilities-symbolic", "#7f8c8d"),
    ("addons", "Add-ons", "application-x-addon-symbolic", "#6c3483"),
]

_FDO_CAT_MAP: Dict[str, str] = {
    "audiovideo": "audio-video",
    "audio": "audio-video",
    "video": "audio-video",
    "music": "audio-video",
    "player": "audio-video",
    "recorder": "audio-video",
    "network": "communication",
    "webbrowser": "communication",
    "email": "communication",
    "chat": "communication",
    "instantmessaging": "communication",
    "news": "communication",
    "feed": "communication",
    "office": "productivity",
    "wordprocessor": "productivity",
    "spreadsheet": "productivity",
    "presentation": "productivity",
    "calendar": "productivity",
    "finance": "productivity",
    "game": "games",
    "graphics": "graphics",
    "photography": "graphics",
    "2dgraphics": "graphics",
    "3dgraphics": "graphics",
    "vectorgraphics": "graphics",
    "rastergraphics": "graphics",
    "development": "development",
    "ide": "development",
    "texteditor": "development",
    "debugger": "development",
    "education": "education",
    "science": "education",
    "math": "education",
    "astronomy": "education",
    "utility": "utilities",
    "system": "utilities",
    "settings": "utilities",
    "accessibility": "utilities",
    "archiving": "utilities",
    "terminalemulator": "utilities",
    "filemanager": "utilities",
}

SPOTLIGHT_PREF_NAMES = [
    "gimp",
    "blender",
    "inkscape",
    "vlc",
    "obs studio",
    "krita",
    "firefox",
    "libreoffice",
    "audacity",
    "thunderbird",
    "visual studio code",
    "telegram",
    "kdenlive",
    "darktable",
    "spotify",
    "discord",
    "chromium",
    "bottles",
    "steam",
    "handbrake",
]

SPOTLIGHT_PALETTE = [
    ("#7b1fa2", "#4a148c"),
    ("#c62828", "#8e0000"),
    ("#1565c0", "#0d47a1"),
    ("#00695c", "#004d40"),
    ("#d84315", "#bf360c"),
    ("#283593", "#1a237e"),
]


def map_category(raw_cats: List[str]) -> str:
    for c in raw_cats or []:
        key = re.sub(r"[^a-z0-9]", "", str(c).lower())
        if key in _FDO_CAT_MAP:
            return _FDO_CAT_MAP[key]
    return "utilities"


def normalize_key(name: str, app_id: str = "") -> str:
    base = (name or app_id or "").strip().lower()
    base = re.sub(r"\.desktop$", "", base)
    base = re.sub(r"[^a-z0-9]+", "", base)
    return base


def _strip_html(text: str) -> str:
    if not text:
        return ""
    text = re.sub(r"</p>\s*<p>", "\n\n", text)
    text = re.sub(r"<li>", "\n• ", text)
    text = re.sub(r"<[^>]+>", "", text)
    text = re.sub(r"\n{3,}", "\n\n", text)
    return text.strip()


@dataclass
class SoftwareApp:
    id: str
    pkg_name: str
    name: str
    summary: str = ""
    description: str = ""
    version: str = ""
    update_version: str = ""
    category: str = "utilities"
    icon_name: str = "application-x-executable"
    icon_path: str = ""
    source: str = ""
    backend_id: str = ""
    installed: bool = False
    updatable: bool = False
    size: str = ""
    license: str = ""
    homepage: str = ""
    launch_cmd: List[str] = field(default_factory=list)
    rating: float = 4.5
    alternatives: List["SoftwareApp"] = field(default_factory=list)

    @property
    def display_key(self) -> str:
        return normalize_key(self.name, self.id)


def _run_capture(cmd: List[str], timeout: int = 20) -> Tuple[int, str, str]:
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
        return p.returncode, p.stdout or "", p.stderr or ""
    except Exception as exc:
        return 1, "", str(exc)


def _run_stream(
    cmd: List[str],
    progress_cb: Optional[Callable[[str], None]] = None,
    timeout: int = 900,
) -> Tuple[bool, str]:
    lines: List[str] = []
    try:
        proc = subprocess.Popen(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            bufsize=1,
        )
        assert proc.stdout is not None
        for raw in proc.stdout:
            line = raw.rstrip()
            if line:
                lines.append(line)
                if progress_cb:
                    progress_cb(line)
        rc = proc.wait(timeout=timeout)
        tail = "\n".join(lines[-25:])
        return rc == 0, tail or ("Completed." if rc == 0 else f"Command exited with status {rc}")
    except Exception as exc:
        return False, str(exc)


def _with_privilege(cmd: List[str], message: str = "") -> List[str]:
    if os.geteuid() == 0:
        return cmd
    mua_sudo = "/opt/unity-7.8/bin/unity-sudo"
    if not os.path.isfile(mua_sudo):
        mua_sudo = shutil.which("unity-sudo") or ""
    if mua_sudo:
        msg = message or "Authentication is required to install, update, or remove software."
        return [mua_sudo, "-t", "Software Center Authentication", "-m", msg, "--"] + cmd
    if shutil.which("pkexec"):
        return ["pkexec"] + cmd
    return cmd


def _parse_appstream_xml_file(
    path: str,
    icon_roots: List[str],
    backend_id: str,
    source_label: str,
    max_items: int = 600,
) -> List[SoftwareApp]:
    apps: List[SoftwareApp] = []
    try:
        opener = gzip.open if path.endswith(".gz") else open
        with opener(path, "rb") as fh:
            tree = ET.parse(fh)
        root = tree.getroot()
    except Exception:
        return apps

    for comp in root.findall(".//component"):
        ctype = comp.attrib.get("type", "")
        if ctype not in ("desktop", "desktop-application", "console-application", ""):
            continue
        cid = (comp.findtext("id") or "").strip()
        pkgname = (comp.findtext("pkgname") or "").strip()
        bundle = comp.find("bundle")
        bundle_val = (bundle.text or "").strip() if bundle is not None else ""
        if backend_id == "flatpak":
            ref_id = cid.removesuffix(".desktop")
            if bundle_val and "/" in bundle_val:
                parts = bundle_val.split("/")
                if len(parts) >= 2:
                    ref_id = parts[1]
            pkg_key = ref_id
        else:
            pkg_key = pkgname or cid.removesuffix(".desktop")
        if not pkg_key:
            continue

        name = ""
        for nel in comp.findall("name"):
            if not nel.attrib:
                name = (nel.text or "").strip()
                break
        if not name:
            name = (comp.findtext("name") or pkg_key).strip()

        summary = ""
        for sel in comp.findall("summary"):
            if not sel.attrib:
                summary = (sel.text or "").strip()
                break
        if not summary:
            summary = (comp.findtext("summary") or "").strip()

        desc_el = comp.find("description")
        desc = ""
        if desc_el is not None:
            parts = []
            for p in desc_el.findall("p"):
                if not p.attrib and p.text:
                    parts.append(p.text.strip())
            desc = "\n\n".join(parts) or "".join(desc_el.itertext()).strip()

        cats = [(c.text or "").strip() for c in comp.findall("./categories/category") if c.text]
        cat = map_category(cats)

        icon_name = "application-x-executable"
        icon_path = ""
        for iel in comp.findall("icon"):
            itype = iel.attrib.get("type", "")
            ival = (iel.text or "").strip()
            if not ival:
                continue
            if itype == "cached":
                for rdir in icon_roots:
                    for sub in ("64x64", "128x128", "48x48", ""):
                        cand = os.path.join(rdir, sub, ival) if sub else os.path.join(rdir, ival)
                        if os.path.isfile(cand):
                            icon_path = cand
                            break
                    if icon_path:
                        break
            elif itype == "stock":
                icon_name = ival
            elif itype == "local" and os.path.isfile(ival):
                icon_path = ival

        homepage = ""
        for uel in comp.findall("url"):
            if uel.attrib.get("type") == "homepage" and uel.text:
                homepage = uel.text.strip()
                break

        lic = (comp.findtext("project_license") or "").strip()
        ver = ""
        rel = comp.find("./releases/release")
        if rel is not None:
            ver = rel.attrib.get("version", "")

        apps.append(
            SoftwareApp(
                id=cid or pkg_key,
                pkg_name=pkg_key,
                name=name,
                summary=summary,
                description=desc or summary,
                version=ver,
                category=cat,
                icon_name=icon_name,
                icon_path=icon_path,
                source=source_label,
                backend_id=backend_id,
                license=lic,
                homepage=homepage,
            )
        )
        if len(apps) >= max_items:
            break
    return apps


class PackageBackend:
    backend_id: str = "generic"
    display_name: str = "System"
    short_label: str = "SYS"
    priority: int = 50  # lower = preferred default

    def is_available(self) -> bool:
        return False

    def list_catalog(self) -> List[SoftwareApp]:
        return []

    def list_installed(self) -> List[SoftwareApp]:
        return []

    def list_updates(self) -> List[SoftwareApp]:
        return []

    def search(self, query: str) -> List[SoftwareApp]:
        q = query.strip().lower()
        if not q:
            return []
        return [
            a
            for a in self.list_catalog()
            if q in a.name.lower() or q in a.summary.lower() or q in a.pkg_name.lower()
        ][:60]

    def get_details(self, app: SoftwareApp) -> SoftwareApp:
        return app

    def install(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return False, "Not implemented"

    def uninstall(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return False, "Not implemented"

    def update(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return False, "Not implemented"

    def update_all(self, progress_cb=None) -> Tuple[bool, str]:
        return False, "Not implemented"

    def refresh_metadata(self) -> Tuple[bool, str]:
        return True, "Metadata refreshed."

    def launch(self, app: SoftwareApp) -> bool:
        if app.launch_cmd:
            try:
                subprocess.Popen(app.launch_cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                return True
            except Exception:
                return False
        if shutil.which(app.pkg_name):
            try:
                subprocess.Popen([app.pkg_name], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                return True
            except Exception:
                return False
        return False


class FlatpakBackend(PackageBackend):
    backend_id = "flatpak"
    display_name = "Flatpak (Flathub)"
    short_label = "Flatpak"
    priority = 10  # Default universal source when present

    def __init__(self):
        self._catalog_cache: Optional[List[SoftwareApp]] = None

    def is_available(self) -> bool:
        return shutil.which("flatpak") is not None

    def _default_remote(self) -> str:
        rc, out, _ = _run_capture(["flatpak", "remotes", "--columns=name"], timeout=5)
        if rc == 0:
            remotes = [r.strip() for r in out.splitlines() if r.strip()]
            if "flathub" in remotes:
                return "flathub"
            if remotes:
                return remotes[0]
        return "flathub"

    def list_catalog(self) -> List[SoftwareApp]:
        if self._catalog_cache is not None:
            return list(self._catalog_cache)

        apps: List[SoftwareApp] = []
        seen = set()
        xml_globs = [
            "/var/lib/flatpak/appstream/*/*/active/appstream.xml.gz",
            os.path.expanduser("~/.local/share/flatpak/appstream/*/*/active/appstream.xml.gz"),
        ]
        for pattern in xml_globs:
            for path in sorted(glob.glob(pattern)):
                base_dir = os.path.dirname(path)
                icon_dir = os.path.join(base_dir, "icons")
                remote = os.path.basename(os.path.dirname(os.path.dirname(base_dir))) or "flathub"
                parsed = _parse_appstream_xml_file(
                    path,
                    [icon_dir],
                    backend_id=self.backend_id,
                    source_label=f"Flatpak ({remote.capitalize()})",
                    max_items=500,
                )
                for a in parsed:
                    if a.pkg_name not in seen:
                        seen.add(a.pkg_name)
                        a.launch_cmd = ["flatpak", "run", a.pkg_name]
                        apps.append(a)

        if not apps:
            rc, out, _ = _run_capture(
                ["flatpak", "remote-ls", "--app", "--columns=application,name,description,version,origin"],
                timeout=15,
            )
            if rc == 0:
                for line in out.splitlines()[:300]:
                    parts = line.split("\t")
                    if len(parts) < 2:
                        continue
                    aid = parts[0].strip()
                    name = parts[1].strip() or aid
                    desc = parts[2].strip() if len(parts) > 2 else ""
                    ver = parts[3].strip() if len(parts) > 3 else ""
                    origin = parts[4].strip() if len(parts) > 4 else "flathub"
                    if aid and aid not in seen:
                        seen.add(aid)
                        apps.append(
                            SoftwareApp(
                                id=aid,
                                pkg_name=aid,
                                name=name,
                                summary=desc,
                                description=desc,
                                version=ver,
                                source=f"Flatpak ({origin.capitalize()})",
                                backend_id=self.backend_id,
                                launch_cmd=["flatpak", "run", aid],
                            )
                        )

        self._catalog_cache = apps
        return list(apps)

    def list_installed(self) -> List[SoftwareApp]:
        rc, out, _ = _run_capture(
            ["flatpak", "list", "--app", "--columns=application,name,version,origin,description"],
            timeout=10,
        )
        if rc != 0:
            return []
        cat_map = {a.pkg_name: a for a in self.list_catalog()}
        res: List[SoftwareApp] = []
        for line in out.splitlines():
            parts = line.split("\t")
            if not parts or not parts[0].strip():
                continue
            aid = parts[0].strip()
            name = parts[1].strip() if len(parts) > 1 and parts[1].strip() else aid
            ver = parts[2].strip() if len(parts) > 2 else ""
            origin = parts[3].strip() if len(parts) > 3 and parts[3].strip() else "flathub"
            desc = parts[4].strip() if len(parts) > 4 else ""
            base = cat_map.get(aid)
            res.append(
                SoftwareApp(
                    id=aid,
                    pkg_name=aid,
                    name=base.name if base else name,
                    summary=base.summary if base and base.summary else desc,
                    description=base.description if base and base.description else desc,
                    version=ver or (base.version if base else ""),
                    category=base.category if base else "utilities",
                    icon_name=base.icon_name if base else aid,
                    icon_path=base.icon_path if base else "",
                    source=f"Flatpak ({origin.capitalize()})",
                    backend_id=self.backend_id,
                    installed=True,
                    license=base.license if base else "",
                    homepage=base.homepage if base else "",
                    launch_cmd=["flatpak", "run", aid],
                )
            )
        return res

    def list_updates(self) -> List[SoftwareApp]:
        rc, out, _ = _run_capture(
            ["flatpak", "remote-ls", "--updates", "--app", "--columns=application,name,version,origin"],
            timeout=25,
        )
        if rc != 0:
            return []
        inst_map = {a.pkg_name: a for a in self.list_installed()}
        updates: List[SoftwareApp] = []
        for line in out.splitlines():
            parts = line.split("\t")
            if not parts or not parts[0].strip():
                continue
            aid = parts[0].strip()
            name = parts[1].strip() if len(parts) > 1 and parts[1].strip() else aid
            new_ver = parts[2].strip() if len(parts) > 2 else ""
            origin = parts[3].strip() if len(parts) > 3 and parts[3].strip() else "flathub"
            base = inst_map.get(aid)
            updates.append(
                SoftwareApp(
                    id=aid,
                    pkg_name=aid,
                    name=base.name if base else name,
                    summary=base.summary if base else "Flatpak application update",
                    description=base.description if base else "",
                    version=base.version if base else "",
                    update_version=new_ver or "latest",
                    category=base.category if base else "utilities",
                    icon_name=base.icon_name if base else aid,
                    icon_path=base.icon_path if base else "",
                    source=f"Flatpak ({origin.capitalize()})",
                    backend_id=self.backend_id,
                    installed=True,
                    updatable=True,
                    launch_cmd=["flatpak", "run", aid],
                )
            )
        return updates

    def search(self, query: str) -> List[SoftwareApp]:
        q = query.strip()
        if not q:
            return []
        local_hits = super().search(q)
        seen = {a.pkg_name for a in local_hits}
        rc, out, _ = _run_capture(
            ["flatpak", "search", "--columns=application,name,description,version,remotes", q],
            timeout=12,
        )
        if rc == 0:
            for line in out.splitlines()[:40]:
                parts = line.split("\t")
                if len(parts) < 2:
                    continue
                aid = parts[0].strip()
                if not aid or aid in seen or "No matches" in aid:
                    continue
                seen.add(aid)
                name = parts[1].strip() or aid
                desc = parts[2].strip() if len(parts) > 2 else ""
                ver = parts[3].strip() if len(parts) > 3 else ""
                rem = parts[4].strip() if len(parts) > 4 and parts[4].strip() else "flathub"
                local_hits.append(
                    SoftwareApp(
                        id=aid,
                        pkg_name=aid,
                        name=name,
                        summary=desc,
                        description=desc,
                        version=ver,
                        source=f"Flatpak ({rem.capitalize()})",
                        backend_id=self.backend_id,
                        launch_cmd=["flatpak", "run", aid],
                    )
                )
        return local_hits[:60]

    def install(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        if os.path.isfile(app.pkg_name):
            return _run_stream(["flatpak", "install", "-y", "--noninteractive", app.pkg_name], progress_cb)
        remote = self._default_remote()
        return _run_stream(["flatpak", "install", "-y", "--noninteractive", remote, app.pkg_name], progress_cb)

    def uninstall(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(["flatpak", "uninstall", "-y", "--noninteractive", app.pkg_name], progress_cb)

    def update(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(["flatpak", "update", "-y", "--noninteractive", app.pkg_name], progress_cb)

    def update_all(self, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(["flatpak", "update", "-y", "--noninteractive"], progress_cb)

    def refresh_metadata(self) -> Tuple[bool, str]:
        self._catalog_cache = None
        rc, out, err = _run_capture(["flatpak", "update", "--appstream", "-y"], timeout=45)
        return rc == 0, (out or err or "Flatpak AppStream refreshed.").strip()


class SnapBackend(PackageBackend):
    backend_id = "snap"
    display_name = "Snap Store"
    short_label = "Snap"
    priority = 20

    def is_available(self) -> bool:
        return shutil.which("snap") is not None

    def list_catalog(self) -> List[SoftwareApp]:
        # Fast curated query using snap find for popular desktop apps if network is available
        apps: List[SoftwareApp] = []
        seen = set()
        for inst in self.list_installed():
            seen.add(inst.pkg_name)
            apps.append(inst)
        rc, out, _ = _run_capture(["snap", "find", "--section=featured"], timeout=8)
        if rc != 0 or len(out.splitlines()) <= 1:
            rc, out, _ = _run_capture(["snap", "find"], timeout=8)
        if rc == 0:
            for line in out.splitlines()[1:45]:
                parts = line.split(None, 4)
                if len(parts) < 5:
                    continue
                name, ver, _pub, _notes, summary = parts
                if name in seen:
                    continue
                seen.add(name)
                apps.append(
                    SoftwareApp(
                        id=f"snap:{name}",
                        pkg_name=name,
                        name=name.replace("-", " ").title(),
                        summary=summary.strip(),
                        description=summary.strip(),
                        version=ver,
                        source="Snap Store",
                        backend_id=self.backend_id,
                        launch_cmd=["snap", "run", name],
                    )
                )
        return apps

    def list_installed(self) -> List[SoftwareApp]:
        rc, out, _ = _run_capture(["snap", "list"], timeout=10)
        if rc != 0:
            return []
        res: List[SoftwareApp] = []
        skip_prefixes = ("core", "bare", "snapd", "gnome-", "gtk-common-themes", "mesa-", "kf5-", "kf6-")
        for line in out.splitlines()[1:]:
            parts = line.split()
            if len(parts) < 4:
                continue
            name, ver = parts[0], parts[1]
            if name.startswith(skip_prefixes):
                continue
            res.append(
                SoftwareApp(
                    id=f"snap:{name}",
                    pkg_name=name,
                    name=name.replace("-", " ").title(),
                    summary="Installed Snap package",
                    description="Installed via Snap Store.",
                    version=ver,
                    icon_name=name,
                    source="Snap Store",
                    backend_id=self.backend_id,
                    installed=True,
                    launch_cmd=["snap", "run", name],
                )
            )
        return res

    def list_updates(self) -> List[SoftwareApp]:
        rc, out, _ = _run_capture(["snap", "refresh", "--list"], timeout=15)
        if rc != 0:
            return []
        updates: List[SoftwareApp] = []
        for line in out.splitlines()[1:]:
            parts = line.split()
            if len(parts) < 2:
                continue
            name, new_ver = parts[0], parts[1]
            updates.append(
                SoftwareApp(
                    id=f"snap:{name}",
                    pkg_name=name,
                    name=name.replace("-", " ").title(),
                    summary="Snap package update available",
                    update_version=new_ver,
                    icon_name=name,
                    source="Snap Store",
                    backend_id=self.backend_id,
                    installed=True,
                    updatable=True,
                    launch_cmd=["snap", "run", name],
                )
            )
        return updates

    def search(self, query: str) -> List[SoftwareApp]:
        q = query.strip()
        if not q:
            return []
        rc, out, _ = _run_capture(["snap", "find", q], timeout=12)
        if rc != 0:
            return []
        res: List[SoftwareApp] = []
        for line in out.splitlines()[1:40]:
            parts = line.split(None, 4)
            if len(parts) < 5:
                continue
            name, ver, _pub, _notes, summary = parts
            res.append(
                SoftwareApp(
                    id=f"snap:{name}",
                    pkg_name=name,
                    name=name.replace("-", " ").title(),
                    summary=summary.strip(),
                    description=summary.strip(),
                    version=ver,
                    icon_name=name,
                    source="Snap Store",
                    backend_id=self.backend_id,
                    launch_cmd=["snap", "run", name],
                )
            )
        return res

    def get_details(self, app: SoftwareApp) -> SoftwareApp:
        rc, out, _ = _run_capture(["snap", "info", app.pkg_name], timeout=8)
        if rc == 0 and out:
            desc_lines = []
            in_desc = False
            for line in out.splitlines():
                if line.startswith("summary:"):
                    app.summary = line.split(":", 1)[1].strip()
                elif line.startswith("license:"):
                    app.license = line.split(":", 1)[1].strip()
                elif line.startswith("contact:") and "http" in line:
                    app.homepage = line.split(":", 1)[1].strip()
                elif line.startswith("description:"):
                    in_desc = True
                elif in_desc:
                    if line.startswith(" ") or line == "":
                        desc_lines.append(line.strip())
                    else:
                        in_desc = False
            if desc_lines:
                app.description = "\n".join(desc_lines).strip()
        return app

    def install(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["snap", "install", app.pkg_name]), progress_cb)

    def uninstall(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["snap", "remove", app.pkg_name]), progress_cb)

    def update(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["snap", "refresh", app.pkg_name]), progress_cb)

    def update_all(self, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["snap", "refresh"]), progress_cb)


class AptDpkgBackend(PackageBackend):
    backend_id = "apt"
    display_name = "System Packages (DEB / APT)"
    short_label = "DEB"
    priority = 30

    def __init__(self):
        self._catalog_cache: Optional[List[SoftwareApp]] = None

    def is_available(self) -> bool:
        return shutil.which("apt-get") is not None and shutil.which("dpkg-query") is not None

    def _installed_pkg_versions(self) -> Dict[str, str]:
        rc, out, _ = _run_capture(["dpkg-query", "-W", "-f=${Package}\t${Version}\t${Status}\n"], timeout=10)
        res: Dict[str, str] = {}
        if rc == 0:
            for line in out.splitlines():
                parts = line.split("\t")
                if len(parts) >= 3 and "install ok installed" in parts[2]:
                    res[parts[0].strip()] = parts[1].strip()
        return res

    def _parse_dep11_yaml(self, path: str, icon_roots: List[str], seen: set, limit: int = 700) -> List[SoftwareApp]:
        apps: List[SoftwareApp] = []
        if yaml is None:
            return apps
        try:
            with gzip.open(path, "rt", encoding="utf-8", errors="ignore") as fh:
                for doc in yaml.load_all(fh, Loader=_YAML_LOADER):
                    if not isinstance(doc, dict):
                        continue
                    if doc.get("Type") not in ("desktop-application", "desktop", "console-application"):
                        continue
                    pkg = str(doc.get("Package") or "").strip()
                    if not pkg or pkg in seen:
                        continue
                    seen.add(pkg)

                    name_obj = doc.get("Name") or {}
                    name = name_obj.get("C") or next(iter(name_obj.values()), pkg) if isinstance(name_obj, dict) else str(name_obj)
                    sum_obj = doc.get("Summary") or {}
                    summary = sum_obj.get("C") or next(iter(sum_obj.values()), "") if isinstance(sum_obj, dict) else str(sum_obj)
                    desc_obj = doc.get("Description") or {}
                    desc_raw = desc_obj.get("C") or next(iter(desc_obj.values()), "") if isinstance(desc_obj, dict) else str(desc_obj)
                    desc = _strip_html(desc_raw) or summary

                    cats = doc.get("Categories") or []
                    cat = map_category(cats if isinstance(cats, list) else [])

                    icon_name = "application-x-executable"
                    icon_path = ""
                    icon_obj = doc.get("Icon") or {}
                    if isinstance(icon_obj, dict):
                        if icon_obj.get("stock"):
                            icon_name = str(icon_obj["stock"])
                        cached = icon_obj.get("cached") or []
                        if isinstance(cached, list):
                            for ci in cached:
                                fname = ci.get("name") if isinstance(ci, dict) else str(ci)
                                if not fname:
                                    continue
                                for rdir in icon_roots:
                                    for sub in ("64x64", "128x128", "48x48"):
                                        cand = os.path.join(rdir, sub, fname)
                                        if os.path.isfile(cand):
                                            icon_path = cand
                                            break
                                    if icon_path:
                                        break
                                if icon_path:
                                    break

                    urls = doc.get("Url") or {}
                    homepage = urls.get("homepage", "") if isinstance(urls, dict) else ""
                    cid = str(doc.get("ID") or pkg)

                    apps.append(
                        SoftwareApp(
                            id=cid,
                            pkg_name=pkg,
                            name=str(name).strip(),
                            summary=str(summary).strip(),
                            description=desc,
                            category=cat,
                            icon_name=icon_name,
                            icon_path=icon_path,
                            source="DEB (APT)",
                            backend_id=self.backend_id,
                            license=str(doc.get("ProjectLicense") or ""),
                            homepage=str(homepage),
                        )
                    )
                    if len(apps) >= limit:
                        break
        except Exception:
            pass
        return apps

    def list_catalog(self) -> List[SoftwareApp]:
        if self._catalog_cache is not None:
            return list(self._catalog_cache)

        installed_map = self._installed_pkg_versions()
        apps: List[SoftwareApp] = []
        seen = set()

        icon_roots = sorted(glob.glob("/var/lib/swcatalog/icons/*"))
        # Prioritize main + universe YAML catalogs
        yaml_files = sorted(glob.glob("/var/lib/swcatalog/yaml/*_dep11_Components-*.yml.gz"))
        for yf in yaml_files:
            if len(apps) >= 750:
                break
            chunk = self._parse_dep11_yaml(yf, icon_roots, seen, limit=max(100, 750 - len(apps)))
            for a in chunk:
                if a.pkg_name in installed_map:
                    a.installed = True
                    a.version = installed_map[a.pkg_name]
                apps.append(a)

        self._catalog_cache = apps
        return list(apps)

    def list_installed(self) -> List[SoftwareApp]:
        inst_map = self._installed_pkg_versions()
        cat = self.list_catalog()
        res: List[SoftwareApp] = []
        for a in cat:
            if a.pkg_name in inst_map:
                a.installed = True
                a.version = inst_map[a.pkg_name]
                res.append(a)
        return res

    def list_updates(self) -> List[SoftwareApp]:
        rc, out, _ = _run_capture(["apt", "list", "--upgradable"], timeout=15)
        if rc != 0:
            return []
        cat_map = {a.pkg_name: a for a in self.list_catalog()}
        updates: List[SoftwareApp] = []
        for line in out.splitlines():
            if "/" not in line or line.startswith("Listing"):
                continue
            pkg = line.split("/", 1)[0].strip()
            parts = line.split()
            new_ver = parts[1] if len(parts) > 1 else ""
            cur_ver = ""
            m = re.search(r"upgradable from:\s*([^\]]+)\]", line)
            if m:
                cur_ver = m.group(1).strip()
            base = cat_map.get(pkg)
            updates.append(
                SoftwareApp(
                    id=base.id if base else pkg,
                    pkg_name=pkg,
                    name=base.name if base else pkg,
                    summary=base.summary if base else "System package update (DEB)",
                    description=base.description if base else "",
                    version=cur_ver or (base.version if base else ""),
                    update_version=new_ver,
                    category=base.category if base else "utilities",
                    icon_name=base.icon_name if base else "package-x-generic",
                    icon_path=base.icon_path if base else "",
                    source="DEB (APT)",
                    backend_id=self.backend_id,
                    installed=True,
                    updatable=True,
                )
            )
        return updates

    def search(self, query: str) -> List[SoftwareApp]:
        q = query.strip()
        if not q:
            return []
        inst_map = self._installed_pkg_versions()
        hits = super().search(q)
        seen = {a.pkg_name for a in hits}
        rc, out, _ = _run_capture(["apt-cache", "search", q], timeout=10)
        if rc == 0:
            for line in out.splitlines()[:50]:
                if " - " not in line:
                    continue
                pkg, summary = line.split(" - ", 1)
                pkg = pkg.strip()
                if pkg in seen or pkg.startswith(("lib", "gir1.2-")):
                    continue
                seen.add(pkg)
                hits.append(
                    SoftwareApp(
                        id=pkg,
                        pkg_name=pkg,
                        name=pkg,
                        summary=summary.strip(),
                        description=summary.strip(),
                        version=inst_map.get(pkg, ""),
                        installed=pkg in inst_map,
                        icon_name="package-x-generic",
                        source="DEB (APT)",
                        backend_id=self.backend_id,
                    )
                )
        return hits[:60]

    def get_details(self, app: SoftwareApp) -> SoftwareApp:
        rc, out, _ = _run_capture(["apt-cache", "show", app.pkg_name], timeout=8)
        if rc == 0 and out:
            for line in out.splitlines():
                if line.startswith("Version:") and not app.version:
                    app.version = line.split(":", 1)[1].strip()
                elif line.startswith("Installed-Size:"):
                    kb = line.split(":", 1)[1].strip()
                    if kb.isdigit():
                        mb = int(kb) / 1024.0
                        app.size = f"{mb:.1f} MB" if mb >= 1.0 else f"{kb} KB"
                elif line.startswith("Homepage:") and not app.homepage:
                    app.homepage = line.split(":", 1)[1].strip()
        return app

    def install(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        target = app.pkg_name
        cmd = _with_privilege(["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "install", "-y", target])
        return _run_stream(cmd, progress_cb)

    def uninstall(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        cmd = _with_privilege(["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "remove", "-y", app.pkg_name])
        return _run_stream(cmd, progress_cb)

    def update(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        cmd = _with_privilege(["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "install", "--only-upgrade", "-y", app.pkg_name])
        return _run_stream(cmd, progress_cb)

    def update_all(self, progress_cb=None) -> Tuple[bool, str]:
        cmd = _with_privilege(["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "upgrade", "-y"])
        return _run_stream(cmd, progress_cb)

    def refresh_metadata(self) -> Tuple[bool, str]:
        self._catalog_cache = None
        ok, out = _run_stream(_with_privilege(["apt-get", "update"]))
        return ok, out


class DnfRpmBackend(PackageBackend):
    backend_id = "dnf"
    display_name = "System Packages (RPM / DNF)"
    short_label = "RPM"
    priority = 30

    def __init__(self):
        self._dnf = shutil.which("dnf5") or shutil.which("dnf") or ""
        self._catalog_cache: Optional[List[SoftwareApp]] = None

    def is_available(self) -> bool:
        return bool(self._dnf) and shutil.which("rpm") is not None

    def _installed_map(self) -> Dict[str, str]:
        rc, out, _ = _run_capture(["rpm", "-qa", "--qf", "%{NAME}\t%{VERSION}-%{RELEASE}\n"], timeout=10)
        res: Dict[str, str] = {}
        if rc == 0:
            for line in out.splitlines():
                parts = line.split("\t")
                if len(parts) >= 2:
                    res[parts[0].strip()] = parts[1].strip()
        return res

    def list_catalog(self) -> List[SoftwareApp]:
        if self._catalog_cache is not None:
            return list(self._catalog_cache)
        inst = self._installed_map()
        apps: List[SoftwareApp] = []
        seen = set()
        icon_roots = ["/usr/share/app-info/icons", "/var/cache/swcatalog/icons"]
        for pattern in ("/var/cache/swcatalog/xml/*.xml.gz", "/usr/share/app-info/xmls/*.xml.gz"):
            for path in sorted(glob.glob(pattern)):
                for a in _parse_appstream_xml_file(path, icon_roots, self.backend_id, "RPM (DNF)", max_items=500):
                    if a.pkg_name not in seen:
                        seen.add(a.pkg_name)
                        if a.pkg_name in inst:
                            a.installed = True
                            a.version = inst[a.pkg_name]
                        apps.append(a)
        self._catalog_cache = apps
        return list(apps)

    def list_installed(self) -> List[SoftwareApp]:
        inst = self._installed_map()
        return [a for a in self.list_catalog() if a.pkg_name in inst]

    def list_updates(self) -> List[SoftwareApp]:
        rc, out, _ = _run_capture([self._dnf, "check-update", "-q"], timeout=30)
        if rc not in (0, 100):
            return []
        inst = self._installed_map()
        updates: List[SoftwareApp] = []
        for line in out.splitlines():
            parts = line.split()
            if len(parts) < 3 or "." not in parts[0]:
                continue
            pkg = parts[0].rsplit(".", 1)[0]
            updates.append(
                SoftwareApp(
                    id=pkg,
                    pkg_name=pkg,
                    name=pkg,
                    summary="RPM package update available",
                    version=inst.get(pkg, ""),
                    update_version=parts[1],
                    icon_name="package-x-generic",
                    source="RPM (DNF)",
                    backend_id=self.backend_id,
                    installed=True,
                    updatable=True,
                )
            )
        return updates

    def search(self, query: str) -> List[SoftwareApp]:
        hits = super().search(query)
        seen = {a.pkg_name for a in hits}
        rc, out, _ = _run_capture([self._dnf, "search", "-q", query], timeout=15)
        if rc == 0:
            for line in out.splitlines()[:50]:
                if " : " not in line:
                    continue
                lhs, summary = line.split(" : ", 1)
                pkg = lhs.strip().rsplit(".", 1)[0]
                if pkg and pkg not in seen:
                    seen.add(pkg)
                    hits.append(
                        SoftwareApp(
                            id=pkg,
                            pkg_name=pkg,
                            name=pkg,
                            summary=summary.strip(),
                            description=summary.strip(),
                            icon_name="package-x-generic",
                            source="RPM (DNF)",
                            backend_id=self.backend_id,
                        )
                    )
        return hits[:60]

    def install(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege([self._dnf, "install", "-y", app.pkg_name]), progress_cb)

    def uninstall(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege([self._dnf, "remove", "-y", app.pkg_name]), progress_cb)

    def update(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege([self._dnf, "upgrade", "-y", app.pkg_name]), progress_cb)

    def update_all(self, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege([self._dnf, "upgrade", "-y"]), progress_cb)

    def refresh_metadata(self) -> Tuple[bool, str]:
        self._catalog_cache = None
        return _run_stream(_with_privilege([self._dnf, "makecache"]))


class PacmanBackend(PackageBackend):
    backend_id = "pacman"
    display_name = "Arch Repositories (Pacman)"
    short_label = "Pacman"
    priority = 30

    def __init__(self):
        self._catalog_cache: Optional[List[SoftwareApp]] = None

    def is_available(self) -> bool:
        return shutil.which("pacman") is not None

    def _installed_map(self) -> Dict[str, str]:
        rc, out, _ = _run_capture(["pacman", "-Q"], timeout=10)
        res: Dict[str, str] = {}
        if rc == 0:
            for line in out.splitlines():
                parts = line.split()
                if len(parts) >= 2:
                    res[parts[0]] = parts[1]
        return res

    def list_catalog(self) -> List[SoftwareApp]:
        if self._catalog_cache is not None:
            return list(self._catalog_cache)
        inst = self._installed_map()
        apps: List[SoftwareApp] = []
        seen = set()
        icon_roots = ["/usr/share/swcatalog/icons", "/usr/share/app-info/icons"]
        for pattern in ("/usr/share/swcatalog/xml/*.xml.gz", "/usr/share/app-info/xmls/*.xml.gz"):
            for path in sorted(glob.glob(pattern)):
                for a in _parse_appstream_xml_file(path, icon_roots, self.backend_id, "Arch (Pacman)", max_items=500):
                    if a.pkg_name not in seen:
                        seen.add(a.pkg_name)
                        if a.pkg_name in inst:
                            a.installed = True
                            a.version = inst[a.pkg_name]
                        apps.append(a)
        self._catalog_cache = apps
        return list(apps)

    def list_installed(self) -> List[SoftwareApp]:
        inst = self._installed_map()
        cat = [a for a in self.list_catalog() if a.pkg_name in inst]
        if cat:
            return cat
        return [
            SoftwareApp(
                id=k,
                pkg_name=k,
                name=k,
                version=v,
                summary="Installed Arch package",
                icon_name="package-x-generic",
                source="Arch (Pacman)",
                backend_id=self.backend_id,
                installed=True,
            )
            for k, v in list(inst.items())[:200]
        ]

    def list_updates(self) -> List[SoftwareApp]:
        rc, out, _ = _run_capture(["pacman", "-Qu"], timeout=15)
        if rc != 0:
            return []
        updates: List[SoftwareApp] = []
        for line in out.splitlines():
            parts = line.split()
            if len(parts) >= 4 and parts[2] == "->":
                updates.append(
                    SoftwareApp(
                        id=parts[0],
                        pkg_name=parts[0],
                        name=parts[0],
                        summary="Arch package update available",
                        version=parts[1],
                        update_version=parts[3],
                        icon_name="package-x-generic",
                        source="Arch (Pacman)",
                        backend_id=self.backend_id,
                        installed=True,
                        updatable=True,
                    )
                )
        return updates

    def search(self, query: str) -> List[SoftwareApp]:
        hits = super().search(query)
        seen = {a.pkg_name for a in hits}
        rc, out, _ = _run_capture(["pacman", "-Ss", query], timeout=12)
        if rc == 0:
            lines = out.splitlines()
            for i in range(0, len(lines) - 1, 2):
                hdr = lines[i].strip()
                desc = lines[i + 1].strip()
                if "/" not in hdr:
                    continue
                parts = hdr.split()
                pkg = parts[0].split("/", 1)[1]
                ver = parts[1] if len(parts) > 1 else ""
                if pkg not in seen:
                    seen.add(pkg)
                    hits.append(
                        SoftwareApp(
                            id=pkg,
                            pkg_name=pkg,
                            name=pkg,
                            summary=desc,
                            description=desc,
                            version=ver,
                            installed="[installed" in hdr,
                            icon_name="package-x-generic",
                            source="Arch (Pacman)",
                            backend_id=self.backend_id,
                        )
                    )
        return hits[:60]

    def install(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["pacman", "-S", "--noconfirm", app.pkg_name]), progress_cb)

    def uninstall(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["pacman", "-Rns", "--noconfirm", app.pkg_name]), progress_cb)

    def update(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["pacman", "-S", "--noconfirm", app.pkg_name]), progress_cb)

    def update_all(self, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["pacman", "-Syu", "--noconfirm"]), progress_cb)

    def refresh_metadata(self) -> Tuple[bool, str]:
        self._catalog_cache = None
        return _run_stream(_with_privilege(["pacman", "-Sy"]))


class ZypperBackend(PackageBackend):
    backend_id = "zypper"
    display_name = "openSUSE Repositories (Zypper)"
    short_label = "RPM"
    priority = 30

    def is_available(self) -> bool:
        return shutil.which("zypper") is not None and shutil.which("rpm") is not None

    def list_updates(self) -> List[SoftwareApp]:
        rc, out, _ = _run_capture(["zypper", "--non-interactive", "list-updates"], timeout=25)
        if rc != 0:
            return []
        updates: List[SoftwareApp] = []
        for line in out.splitlines():
            if "|" not in line or line.startswith(("S ", "--")):
                continue
            cols = [c.strip() for c in line.split("|")]
            if len(cols) >= 5 and cols[0] == "v":
                updates.append(
                    SoftwareApp(
                        id=cols[2],
                        pkg_name=cols[2],
                        name=cols[2],
                        version=cols[3],
                        update_version=cols[4],
                        summary="Zypper package update available",
                        icon_name="package-x-generic",
                        source="RPM (Zypper)",
                        backend_id=self.backend_id,
                        installed=True,
                        updatable=True,
                    )
                )
        return updates

    def install(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["zypper", "--non-interactive", "install", app.pkg_name]), progress_cb)

    def uninstall(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["zypper", "--non-interactive", "remove", app.pkg_name]), progress_cb)

    def update(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["zypper", "--non-interactive", "update", app.pkg_name]), progress_cb)

    def update_all(self, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["zypper", "--non-interactive", "update"]), progress_cb)


class ApkBackend(PackageBackend):
    backend_id = "apk"
    display_name = "Alpine Packages (APK)"
    short_label = "APK"
    priority = 30

    def is_available(self) -> bool:
        return shutil.which("apk") is not None

    def install(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["apk", "add", app.pkg_name]), progress_cb)

    def uninstall(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["apk", "del", app.pkg_name]), progress_cb)

    def update_all(self, progress_cb=None) -> Tuple[bool, str]:
        return _run_stream(_with_privilege(["apk", "upgrade"]), progress_cb)


class BackendManager:
    """Discovers available backends on the host distro and merges catalogs with Flatpak default."""

    def __init__(self):
        self._lock = threading.Lock()
        candidates: List[PackageBackend] = [
            FlatpakBackend(),
            SnapBackend(),
            AptDpkgBackend(),
            DnfRpmBackend(),
            PacmanBackend(),
            ZypperBackend(),
            ApkBackend(),
        ]
        self.backends: List[PackageBackend] = sorted(
            [b for b in candidates if b.is_available()],
            key=lambda b: b.priority,
        )
        self.by_id: Dict[str, PackageBackend] = {b.backend_id: b for b in self.backends}
        self._merged_catalog: Optional[List[SoftwareApp]] = None

    def backend_summary_labels(self) -> List[str]:
        return [b.short_label for b in self.backends]

    def get_backend(self, backend_id: str) -> Optional[PackageBackend]:
        return self.by_id.get(backend_id)

    def _merge_apps(self, raw_apps: List[SoftwareApp]) -> List[SoftwareApp]:
        """Merges duplicates across backends, keeping highest-priority backend (Flatpak default) primary."""
        groups: Dict[str, List[SoftwareApp]] = {}
        order: List[str] = []
        for app in raw_apps:
            key = app.display_key
            if not key:
                continue
            if key not in groups:
                groups[key] = []
                order.append(key)
            groups[key].append(app)

        merged: List[SoftwareApp] = []
        for key in order:
            variants = sorted(
                groups[key],
                key=lambda a: (0 if a.installed else 1, self.by_id[a.backend_id].priority if a.backend_id in self.by_id else 99),
            )
            primary = variants[0]
            # Inherit richer icon/summary/category from sibling sources if primary lacks them
            for v in variants[1:]:
                if not primary.icon_path and v.icon_path:
                    primary.icon_path = v.icon_path
                if not primary.summary and v.summary:
                    primary.summary = v.summary
                if len(v.description) > len(primary.description):
                    primary.description = v.description
                if primary.category == "utilities" and v.category != "utilities":
                    primary.category = v.category
            primary.alternatives = variants
            merged.append(primary)
        return merged

    def get_catalog(self, force: bool = False) -> List[SoftwareApp]:
        if self._merged_catalog is not None and not force:
            return list(self._merged_catalog)
        raw: List[SoftwareApp] = []
        for b in self.backends:
            try:
                raw.extend(b.list_catalog())
            except Exception:
                pass
        # Sync installed state
        inst_keys = set()
        for b in self.backends:
            try:
                for ia in b.list_installed():
                    inst_keys.add((ia.backend_id, ia.pkg_name))
            except Exception:
                pass
        for a in raw:
            if (a.backend_id, a.pkg_name) in inst_keys:
                a.installed = True
        merged = self._merge_apps(raw)
        self._merged_catalog = merged
        return list(merged)

    def get_spotlight_and_picks(self) -> Tuple[List[SoftwareApp], List[SoftwareApp]]:
        cat = self.get_catalog()
        if not cat:
            return [], []
        by_low = {a.name.lower(): a for a in cat}
        featured: List[SoftwareApp] = []
        used = set()
        for pref in SPOTLIGHT_PREF_NAMES:
            for lname, app in by_low.items():
                if pref in lname and app.display_key not in used and app.summary:
                    featured.append(app)
                    used.add(app.display_key)
                    break
            if len(featured) >= 18:
                break
        if len(featured) < 12:
            for app in cat:
                if app.display_key not in used and app.summary and (app.icon_path or app.icon_name != "application-x-executable"):
                    featured.append(app)
                    used.add(app.display_key)
                if len(featured) >= 18:
                    break
        spotlight = featured[:6]
        picks = featured[6:18] if len(featured) > 6 else featured
        return spotlight, picks

    def get_category_apps(self, category_id: str) -> List[SoftwareApp]:
        return [a for a in self.get_catalog() if a.category == category_id]

    def get_installed(self) -> List[SoftwareApp]:
        raw: List[SoftwareApp] = []
        for b in self.backends:
            try:
                raw.extend(b.list_installed())
            except Exception:
                pass
        return sorted(raw, key=lambda a: a.name.lower())

    def get_updates(self) -> List[SoftwareApp]:
        raw: List[SoftwareApp] = []
        for b in self.backends:
            try:
                raw.extend(b.list_updates())
            except Exception:
                pass
        return sorted(raw, key=lambda a: a.name.lower())

    def search(self, query: str) -> List[SoftwareApp]:
        q = query.strip().lower()
        if not q:
            return []
        raw: List[SoftwareApp] = []
        for b in self.backends:
            try:
                raw.extend(b.search(query))
            except Exception:
                pass
        merged = self._merge_apps(raw)

        def _rank(a: SoftwareApp):
            n = (a.name or "").strip().lower()
            p = (a.pkg_name or "").strip().lower()
            if n == q or p == q:
                tier = 0
            elif n.startswith(q) or p.startswith(q):
                tier = 1
            elif f" {q}" in n:
                tier = 2
            elif q in n or q in p:
                tier = 3
            else:
                tier = 4
            prio = self.by_id[a.backend_id].priority if a.backend_id in self.by_id else 99
            return (tier, prio, 0 if a.installed else 1, len(n), n)

        return sorted(merged, key=_rank)

    def install(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        b = self.get_backend(app.backend_id)
        if not b:
            return False, f"Backend {app.backend_id} unavailable"
        ok, msg = b.install(app, progress_cb=progress_cb)
        if ok:
            app.installed = True
            self._merged_catalog = None
        return ok, msg

    def uninstall(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        b = self.get_backend(app.backend_id)
        if not b:
            return False, f"Backend {app.backend_id} unavailable"
        ok, msg = b.uninstall(app, progress_cb=progress_cb)
        if ok:
            app.installed = False
            self._merged_catalog = None
        return ok, msg

    def update(self, app: SoftwareApp, progress_cb=None) -> Tuple[bool, str]:
        b = self.get_backend(app.backend_id)
        if not b:
            return False, f"Backend {app.backend_id} unavailable"
        ok, msg = b.update(app, progress_cb=progress_cb)
        if ok:
            app.updatable = False
            self._merged_catalog = None
        return ok, msg

    def update_all(self, progress_cb=None) -> Tuple[bool, str]:
        logs = []
        all_ok = True
        for b in self.backends:
            if progress_cb:
                progress_cb(f"=== Updating {b.display_name} ===")
            ok, msg = b.update_all(progress_cb=progress_cb)
            if not ok:
                all_ok = False
            if msg:
                logs.append(f"[{b.short_label}] {msg}")
        self._merged_catalog = None
        return all_ok, "\n".join(logs)

    def refresh_all(self, progress_cb=None) -> Tuple[bool, str]:
        self._merged_catalog = None
        msgs = []
        for b in self.backends:
            if progress_cb:
                progress_cb(f"Refreshing {b.display_name}...")
            ok, msg = b.refresh_metadata()
            msgs.append(f"[{b.short_label}] {'OK' if ok else msg}")
        return True, " · ".join(msgs)
