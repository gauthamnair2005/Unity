"""
Flavor-Aware Real OS Logo Resolver for Unity 7.8.1 (MUA)
Resolves the real installed OS / Ubuntu flavor logo directly from the host OS
(never generates synthetic logos). On Ubuntu systems, detects the installed
Ubuntu flavor (Ubuntu Unity, Kubuntu, Xubuntu, Lubuntu, Ubuntu MATE, Budgie,
Cinnamon, Studio, Edubuntu, Kylin) and returns the flavor's real logo asset
before falling back to base Ubuntu.
"""

import os


_FLAVOR_TABLE = [
    ("ubuntu-unity", "Ubuntu Unity", [
        "/usr/share/plymouth/themes/ubuntu-unity/bgrt-fallback.png",
        "/usr/share/unity/icons/launcher_bfb.svg",
        "/usr/share/ubuntu-unity/logos/unity-greeter-logo.png",
    ]),
    ("kubuntu", "Kubuntu", [
        "/usr/share/pixmaps/kubuntu-logo.svg",
        "/usr/share/pixmaps/kubuntu-logo.png",
        "/usr/share/plymouth/themes/kubuntu-logo/kubuntu-logo.png",
        "/usr/share/plymouth/themes/kubuntu-logo/bgrt-fallback.png",
    ]),
    ("xubuntu", "Xubuntu", [
        "/usr/share/pixmaps/xubuntu-logo.svg",
        "/usr/share/pixmaps/xubuntu-logo.png",
        "/usr/share/plymouth/themes/xubuntu-logo/logo.png",
        "/usr/share/plymouth/themes/xubuntu-logo/bgrt-fallback.png",
    ]),
    ("lubuntu", "Lubuntu", [
        "/usr/share/pixmaps/lubuntu-logo.svg",
        "/usr/share/pixmaps/lubuntu-logo.png",
        "/usr/share/plymouth/themes/lubuntu-logo/lubuntu-logo.png",
        "/usr/share/plymouth/themes/lubuntu-logo/bgrt-fallback.png",
    ]),
    ("ubuntu-mate", "Ubuntu MATE", [
        "/usr/share/pixmaps/ubuntu-mate-logo.svg",
        "/usr/share/pixmaps/ubuntu-mate-logo.png",
        "/usr/share/plymouth/themes/ubuntu-mate-logo/ubuntu-mate-logo.png",
        "/usr/share/plymouth/themes/ubuntu-mate-logo/bgrt-fallback.png",
    ]),
    ("ubuntu-budgie", "Ubuntu Budgie", [
        "/usr/share/pixmaps/ubuntu-budgie-logo.svg",
        "/usr/share/pixmaps/ubuntu-budgie-logo.png",
        "/usr/share/plymouth/themes/ubuntu-budgie-logo/ubuntu-budgie-logo.png",
    ]),
    ("ubuntucinnamon", "Ubuntu Cinnamon", [
        "/usr/share/pixmaps/ubuntucinnamon-logo.svg",
        "/usr/share/plymouth/themes/ubuntucinnamon-spinner/bgrt-fallback.png",
    ]),
    ("ubuntustudio", "Ubuntu Studio", [
        "/usr/share/pixmaps/ubuntustudio-logo.svg",
        "/usr/share/plymouth/themes/ubuntustudio-logo/logo.png",
    ]),
    ("edubuntu", "Edubuntu", [
        "/usr/share/pixmaps/edubuntu-logo.svg",
        "/usr/share/plymouth/themes/edubuntu-logo/logo.png",
    ]),
    ("ubuntukylin", "Ubuntu Kylin", [
        "/usr/share/pixmaps/ubuntukylin-logo.svg",
        "/usr/share/plymouth/themes/ubuntukylin-logo/logo.png",
    ]),
]

_REAL_ICON_DIRS = (
    "/usr/share/pixmaps",
    "/usr/share/icons/hicolor/scalable/apps",
    "/usr/share/icons/hicolor/scalable/places",
    "/usr/share/icons/hicolor/256x256/apps",
    "/usr/share/icons/hicolor/256x256/places",
    "/usr/share/icons/hicolor/128x128/apps",
    "/usr/share/icons/hicolor/128x128/places",
    "/usr/share/icons/hicolor/64x64/apps",
    "/usr/share/icons/hicolor/48x48/apps",
    "/usr/share/icons/Yaru/256x256/places",
    "/usr/share/icons/Yaru/scalable/places",
)


def read_os_release():
    data = {}
    for p in ("/etc/os-release", "/usr/lib/os-release"):
        if not os.path.isfile(p):
            continue
        try:
            with open(p, "r", encoding="utf-8", errors="ignore") as f:
                for ln in f:
                    ln = ln.strip()
                    if "=" in ln and not ln.startswith("#"):
                        k, v = ln.split("=", 1)
                        v = v.strip().strip('"').strip("'")
                        if v and k not in data:
                            data[k] = v
            if data:
                break
        except Exception:
            pass
    return data


def _resolve_plymouth_logo():
    for cfg in ("/etc/alternatives/default.plymouth", "/usr/share/plymouth/themes/default.plymouth"):
        if not os.path.isfile(cfg):
            continue
        image_dir = ""
        try:
            with open(cfg, "r", encoding="utf-8", errors="ignore") as f:
                for ln in f:
                    ln = ln.strip()
                    if ln.startswith("ImageDir="):
                        image_dir = ln.split("=", 1)[1].strip().strip('"')
                        break
        except Exception:
            continue
        if not image_dir or not os.path.isdir(image_dir):
            continue
        base = os.path.basename(image_dir.rstrip("/"))
        if base.lower() in ("bgrt", "spinner", "details", "ubuntu-text"):
            continue
        for fn in (
            "bgrt-fallback.png",
            "bgrt-fallback.svg",
            f"{base}-logo.png",
            f"{base}-logo.svg",
            "logo.png",
            "logo.svg",
            f"{base}.png",
            f"{base}.svg",
        ):
            cand = os.path.join(image_dir, fn)
            if os.path.isfile(cand):
                return cand, base
    return None, None


def _find_real_os_icon(name):
    if not name:
        return None
    for d in _REAL_ICON_DIRS:
        for ext in (".svg", ".png"):
            p = os.path.join(d, name + ext)
            if os.path.isfile(p):
                return p
    return None


def resolve_os_branding():
    """Return (logo_file_path_or_None, display_os_name, flavor_label_or_None)."""
    osr = read_os_release()
    os_id = osr.get("ID", "").lower()
    id_like = osr.get("ID_LIKE", "").lower()
    pretty = osr.get("PRETTY_NAME") or osr.get("NAME") or "Linux"
    version_id = osr.get("VERSION_ID", "")
    os_logo = osr.get("LOGO", "")

    flavor_label = None
    logo_path = None

    if os_id == "ubuntu" or "ubuntu" in id_like:
        # 1. Active Plymouth flavor theme first
        ply_path, ply_base = _resolve_plymouth_logo()
        if ply_path:
            logo_path = ply_path
            for fid, fname, _ in _FLAVOR_TABLE:
                if ply_base and fid in ply_base.lower():
                    flavor_label = fname
                    break
            if not flavor_label and ply_base:
                flavor_label = ply_base.replace("-", " ").title()

        # 2. Known Ubuntu flavor installed assets
        if not logo_path:
            for _fid, fname, paths in _FLAVOR_TABLE:
                for p in paths:
                    if os.path.isfile(p):
                        logo_path = p
                        flavor_label = fname
                        break
                if logo_path:
                    break

        if flavor_label and flavor_label.lower() not in pretty.lower():
            pretty = f"{flavor_label} {version_id}".strip() if version_id else flavor_label

    # 3. Real distro-installed logo from /etc/os-release LOGO= or distributor-logo
    if not logo_path:
        cands = []
        if os_logo:
            cands.append(os_logo)
            if "-icon" not in os_logo:
                cands.append(os_logo + "-icon")
        if os_id:
            cands.extend([f"distributor-logo-{os_id}", f"{os_id}-logo"])
        cands.append("distributor-logo")
        for c in cands:
            found = _find_real_os_icon(c)
            if found:
                logo_path = found
                break

    # 4. Plymouth emblem for non-Ubuntu distros
    if not logo_path:
        ply_path, _ = _resolve_plymouth_logo()
        if ply_path:
            logo_path = ply_path

    return logo_path, pretty, flavor_label
