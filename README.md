# Unity 7.8.1 — Standalone Classic Unity Desktop & MUA Suite on Rust Wayland / X11

**Unity 7.8.1** is a **100% standalone, multi-distro** continuation of the classic Unity 7 desktop environment — decoupled from legacy Unity 7.7 and GNOME desktop components (`gnome-session`, `gnome-shell`, `gnome-control-center`, `unity-settings-daemon`, `nautilus`). It installs and runs cleanly from a **bare-bones server OS** (Ubuntu, Debian, Fedora, Arch, openSUSE) inside a self-contained `/opt/unity-7.8` prefix, featuring:

- Our own **memory-safe Rust Wayland DRM/KMS compositor** (`wayland-rs/`) hosting the authentic C++ Unity 7.8 shell over hardware GLAMOR `Xwayland` (plus X11 fallback).
- **GPU-Accelerated Chameleon Glass** (`Unity-Chameleon` GTK3 theme + exact Nux `BlendOverlay(B, L)` Dash/Panel/Quicklist shaders + wallpaper-synced or custom **Dynamic Accent Colors**).
- **Flat Yaru-Inspired Rounded Icon Theme** (`174` colorful flat rounded-corner icons for apps, folders, and mimetypes, while preserving pure monochrome symbolic icons for MUA bottom lens bars and Dash scopes).
- A complete **Modern Unity App (MUA)** desktop suite: **Files** (with Dash-style bottom lens multi-tabs & native Google Drive/OneDrive), **Software Center** (distro-agnostic Flatpak/Snap/APT/DNF/Pacman/Zypper/APK), **Settings & Tweaks** (Bluetooth battery, Digital Wellbeing, Parental Controls, OAuth2/2FA), **Notes**, **Terminal**, **Archive Manager**, **Clock**, **Media Player**, **Run Dialog (`Super+R`)**, and **Native MUA Polkit Agent + GUI-Sudo**.

---

## Screenshots

### MUA Software Center & MUA Files (Dash-Style Bottom Lens Multi-Tabs)
| MUA Software Center (GNOME Software 3.x Inspired) | MUA Files (Bottom Lens Multi-Tabs + Cloud Drives) |
| :---: | :---: |
| ![MUA Software Center](docs/screenshots/mua-software.png) | ![MUA Files](docs/screenshots/mua-files.png) |

### MUA Run Dialog (`Super+R`) & Native MUA Polkit / GUI-Sudo
| MUA Run Dialog (`Super+R`) | Native MUA Polkit Agent & GUI-Sudo |
| :---: | :---: |
| ![MUA Run Dialog](docs/screenshots/mua-run-dialog.png) | ![MUA Polkit Auth](docs/screenshots/mua-polkit-auth.png) |

### Revamped Flat Yaru-Inspired Rounded Icons (with Intact Monochrome UI Symbols)
![Flat Yaru-Inspired Icon Theme](docs/screenshots/icons-yaru-flat.png)

---

## Highlights

- **100% Standalone & Multi-Distro Bare-Bones Ready**:
  - Zero dependency on `gnome-session`, `gnome-shell`, `gnome-control-center`, `unity-settings-daemon`, `gnome-settings-daemon`, `ubuntu-unity-desktop`, `mate-polkit`, or `nautilus`.
  - Ships its own standalone `unity-78-session-manager`, `unity-78-settings-daemon`, `unity-78-media-keys`, `unity-78-wellbeing`, and `unity-polkit-agent`.
  - Auto-detecting dependency installer (`apt-get`, `dnf`, `pacman`, `zypper`) + one-command `sudo ./install.sh`.
- **GPU Chameleon Glass & Dynamic Accent Colors**:
  - Exact Nux `libnux-graphics` `BlendOverlay(B, L)` + Quicklist/Tooltip GPU shaders across Dash, Top Panel, Launcher context menus, Desktop right-click menu, and all MUA windows.
  - Wallpaper Chameleon accent color engine (`chameleon.py`) with automatic wallpaper-synced accents or custom accent presets in Settings → Tweaks.
- **Native MUA Desktop Suite (`apps/`)**:
  - **MUA Software Center (`unity-software`)**: Package-manager independent with **Flatpak** (default), **Snap**, and native distro repos (**APT/dpkg**, **DNF/RPM**, **Pacman**, **Zypper**, **APK**) — featuring GNOME Software 3.x-inspired Spotlight banner, Editor's Picks, Categories, Updates, Search, and App Details.
  - **MUA Files (`unity-files`) & Desktop (`unity-desktop`)**: Unity Dash-style bottom Lens/Scope multi-tabs (`Ctrl+T`, `Ctrl+W`, `Ctrl+Tab`, `Alt+1..9`), native **Google Drive & Microsoft OneDrive** browsing after normal browser sign-in, Open as Administrator, recursive copy/delete, Extract/Compress, and bottom-right Desktop icons.
  - **Unified Settings & Tweaks (`unity-control-center`)**: Merged Tweak Tool & Control Center with Chameleon/Accent controls, live **Bluetooth device battery levels**, normal-user **Google & Microsoft Online Accounts** (browser OAuth2 + native Files mount), Power, Digital Wellbeing, and Parental Controls.
  - **MUA Polkit Agent & GUI-Sudo (`unity-polkit-agent`, `unity-sudo`, `unity-askpass`)**: Default OS-wide `org.freedesktop.PolicyKit1.AuthenticationAgent`, `SUDO_ASKPASS`/`SSH_ASKPASS`, and `gksudo`/`gksu`/`kdesudo`/`kdesu` shims with Chameleon glass, multi-user selector, Caps Lock indicator, and PAM 2FA/fingerprint info support.
  - **MUA Run Dialog (`unity-run`, `Super+R`)**: Instant search across `.desktop` apps, `$PATH` commands, folders, URLs, and history, with **Run in Terminal** (`Ctrl+Enter`) and **Run as Administrator** (`Ctrl+Shift+Enter`).
  - **MUA Notes (`unity-notes`)**, **Terminal (`unity-terminal`)**, **Archive Manager (`unity-archiver`)**, **Clock (`unity-clock`)**, **Media Player (`unity-media-player`)**, and **Clipboard & Emoji Manager (`Super+V`, `Super+.`)**.
- **Flat Yaru-Inspired Rounded Icon Theme (`Unity-Mono-Flat`)**:
  - `174` colorful flat rounded-corner icons for applications, folders, and mimetypes (including differentiated LibreOffice Writer, Notes, and Text Editor icons) alongside `174` pure-white monochrome `*-symbolic` icons for MUA bottom lens bars and Dash scopes.
- **Distro-Agnostic Host OS Logo, HUD, Global AppMenu & Multi-Threaded Dash Scopes**:
  - Flavor-aware OS logo resolution from `/etc/os-release` / icon theme.
  - Working Alt-HUD, Global Menu (`indicator-appmenu`), unified Chameleon Top Panel Shell (`unity-78-panel-shell`), and 12 account-free, zero-API-key Dash Scopes with in-Dash audio streaming and zero-disk-cache RAM cleanup.
- **Own Native Rust Wayland Compositor (`wayland-rs/`)**:
  - Built with `smithay 0.7.1` + DRM/KMS + GBM + EGL/GLES2 + `zwp_linux_dmabuf_v1` v4 + `libinput` 3- and 4-finger touchpad gestures, hosting the real C++ Unity 7.8 stack over GLAMOR `Xwayland`.

---

## Repository Structure

```text
Unity/
├── install.sh             # One-command standalone installer for bare-bones servers & desktops
├── unity/                 # Core Unity 7.8 shell (Compiz plugin, Dash, HUD, Launcher, GPU shaders)
├── indicators/            # HUD service, indicator-appmenu (Global Menu), indicator-application
├── scopes/                # Multi-threaded scope daemon, Vala host, Home order shim, music player, icons & .scope files
├── apps/                  # Native MUA suite (mua toolkit, Files, Software, Settings, Auth/Polkit/Sudo, Run, Notes, Terminal, Clock, Archiver, Media, Panel Shell, Clipboard/Emoji)
├── themes/                # Unity-Chameleon GTK3 theme & Flat Yaru-inspired Unity-Mono-Flat icon theme
├── wayland-rs/            # Memory-safe Rust Wayland DRM/KMS compositor (Smithay 0.7)
├── wayland/               # Wayland session launcher & desktop entry (`Unity 7.8 (Wayland)`)
├── session/               # Standalone session manager, settings daemon, media keys, wellbeing, systemd user units & autostart masks
├── scripts/               # Multi-distro dep installer, build-all.sh, install-session.sh, icon generator, verify-standalone.sh
└── docs/                  # Architecture, scopes reference, build docs, and screenshots
```

---

## Quick Start (Ubuntu / Debian / Fedora / Arch / openSUSE)

### One-Command Bare-Bones Install
```bash
sudo ./install.sh
```
*(Optional flags: `--deps-only`, `--build-only`, `--install-only`, `--no-wayland`, `--no-dm`, `--prefix=/opt/unity-7.8`)*

### Step-by-Step Build
```bash
# 1. Install low-level build & runtime dependencies (auto-detects apt/dnf/pacman/zypper)
sudo ./scripts/install-build-deps.sh

# 2. Build all standalone Unity 7.8 components into /opt/unity-7.8
./scripts/build-all.sh

# 3. Install Display Manager sessions, OS-wide MUA auth defaults, and unity-78-* systemd user units
sudo ./scripts/install-session.sh

# 4. Run the standalone independence audit
./scripts/verify-standalone.sh
```

Log out and select **Unity 7.8 (Wayland)** or **Unity 7.8** in your Display Manager.

---

## Documentation

- [3-Way Release & Isolation Strategy](docs/WORKFLOW.md)
- [Architecture & Isolation Model](docs/ARCHITECTURE.md)
- [Dash Scopes, Specifiers, Filters & Privacy Cleaner](docs/SCOPES.md)
- [Building & Troubleshooting Guide](docs/BUILDING.md)

---

## AI-Assisted Development Acknowledgement

> **Transparency Note:** The codebase, scripts, shaders, MUA applications, icon generators, and documentation in Unity 7.8.1 were created with **AI-generated code and AI assistance**. Every component was guided by a structured engineering roadmap, deliberate human prompts, design specifications, and iterative feedback, and has been thoroughly reviewed, visually verified, and tested end-to-end on real Unity 7.8 sessions and automated standalone audits (`scripts/verify-standalone.sh`).

---

## Privacy & Credentials

- **Zero API keys or secrets** are stored in this repository.
- All online Dash lenses use free, public, account-free endpoints with ephemeral RAM-only caching.
- Google Drive & Microsoft OneDrive accounts authenticate directly via the user's browser and store tokens locally in the user's own config directory.

## License

Core Unity shell, indicators, and Control Center components remain under their respective GPLv3 / LGPLv3 licenses (Canonical Ltd. & contributors). Unity 7.8 additions and the MUA suite are licensed under GPL-3.0-or-later.
