# Unity 7.8.1 — Classic Unity Desktop on Native Rust Wayland DRM/KMS (Ubuntu 26.10+)

**Unity 7.8.1** brings the authentic Unity 7 desktop experience onto our own **memory-safe Rust Wayland DRM/KMS compositor** (zero `Xorg`, zero `labwc`, zero Lomiri) hosting the real C++ Unity 7.8 shell over hardware-accelerated fullscreen GLAMOR `Xwayland` — complete with Launcher hover effects, smooth window animations, native multi-touch touchpad gestures, full Logout/Power session management, compact Control Center 7.8.1 with Mouse & Touchpad Reverse Scrolling, and bundled native **Unity Files**, **Unity Desktop** (bottom-right Home & Trash, toggleable icons), **Unity Notes**, **Unity Archive Manager**, **Unity Clock**, **Unity Calculator**, and **Unity Tweak Tool** in a **100% self-contained `/opt/unity-7.8` prefix**.

---

## Highlights

- **Distro-Agnostic Host OS Logo**: Automatically resolves the host distribution's logo from `/etc/os-release` (`LOGO=`), the active GTK icon theme (`distributor-logo` / `start-here`), or `/usr/share/pixmaps/` for the Dash & HUD launcher buttons—no hardcoded distro branding.
- **Working HUD & Global AppMenu**: Full Alt-triggered Heads-Up Display wired to active application menus (`indicator-appmenu` + `hud-service`).
- **Compiled-From-Scratch Panel Suite**: Every top-panel applet is built into the isolated prefix—including:
  - **Power Indicator** with integrated **screen brightness slider** right inside the battery menu.
  - **Sound Indicator** with live **in-Dash & background music playback controls** (Play/Pause/Stop + track metadata).
  - **Native Network Indicator** (`AppIndicator3` + `libnm`) with Wi-Fi, Ethernet, and VPN status.
  - Date/Time, Bluetooth, Keyboard, Printers, Notifications, Session, and Application indicators.
- **Modern Multi-Threaded Dash Scopes & Lenses (100% Free, Account-Free, Zero API Keys)**:
  - **Deterministic Home Dash Hierarchy**: Always prioritizes **Local Applications → Local Files → Wikipedia → Pictures → News → AI Chat → Weather → Videos → Music → Shopping → Books → Recipes**.
  - **Zero Per-Keystroke Lag**: Persistent multi-threaded Unix-socket daemon (`unity-legacy-scope-daemon`) with instant specifier short-circuiting (`wiki:`, `weather:`, `shop:`, `book:`, `music:`, `yt:`, `photo:`, `news:`, `recipe:`, `chat:`, `calc:`) and generation-based typing debounce.
  - **Zero-Preload Click-Time Descriptions**: Search returns lightweight cards immediately; clicking any result fetches clean, Dash-sized full descriptions on demand (Wikipedia multi-paragraph articles + Wikidata facts, YouTube video descriptions + stats, full 20-ingredient Recipes + directions, Open Library/Apple Books synopses, 5-day Weather forecasts, News article leads + `og:image`).
  - **Provider Icon Resolution & Vector Badges**: News and web results automatically resolve 128×128 publisher logos (Reuters, BBC, Guardian, AP, etc.) or fall back to crisp 128×128 vector SVG badges.
  - **Full-Song In-Dash Audio Player**: Streams full-length songs right inside Dash Preview or in background mode via GStreamer 1.0 + MPRIS2 (controlled from the top-panel Sound Indicator).
  - **Keyless Free AI Chat Lens**: Account-free, stateless AI Q&A inside Home Dash and the AI Chat lens with Concise / Detailed / Code style filters.
  - **Zero-Disk-Cache Dash Cleaner**: Event-driven daemon clears in-memory caches and frees RAM automatically when the Dash or Preview closes (while preserving active background Dash music until stopped).
- **Own Native Rust Wayland Compositor (`Unity 7.8 (Wayland)` — `wayland-rs/`)**: Built in memory-safe Rust (`smithay 0.7.1` + DRM/KMS + GBM + EGL/GLES2 + `zwp_linux_dmabuf_v1` v4 GPU feedback + `wp_viewporter` + `libseat` + `libinput`) right alongside **Unity 7.8 (X11)** in one unified source tree—zero `Xorg`, zero `labwc`, zero Lomiri. By default (`--host-unity`), it hosts the **100% real unmodified `/opt/unity-7.8/` C++ Unity 7.8 stack** (Compiz + Nux `libunityshell.so`, real hover/accordion animations, real `unity-panel-service`, all 11 real indicators, real Global AppMenus, real HUD, real Dash & 12 scopes, and all X11 + Wayland apps) over hardware-accelerated fullscreen GLAMOR `Xwayland` while dispatching native Rust `libinput` 3- & 4-finger touchpad gestures directly to Compiz/Unity D-Bus. (An experimental pure-Rust `--native-shell` mode is also included.)
- **Bundled Native Unity 7.8.1 Apps (GTK3 / GIO)**:
  - **Unity Files & Desktop Backend** (`unity-files` with recursive copy/delete, Duplicate, Copy Path, Extract/Compress, smart file opening + `unity-desktop` with bottom-right Home & Trash, compact spacing, and live Show/Hide Desktop Icons toggle).
  - **Unity Notes** (`unity-notes` — Gedit-style multi-tab text & code editor with Find & Replace, Undo/Redo, Word Wrap, Font Zoom, and Global Menu/HUD integration).
  - **Unity Archive Manager** (`unity-archiver` — native archiver supporting `.zip`, `.tar*`, `.7z`, `.rar` with Extract Here, Compress, and Integrity Testing).
  - **Unity Clock** (World Clocks, Alarms, Stopwatch, Countdown Timer with Cairo progress ring).
  - **Unity Calculator** (Basic, Scientific, and Programmer HEX/DEC/OCT/BIN modes).
  - **Unity Tweak Tool 7.8.1** (Launcher, Panel, Virtual Desktops, 3/4-Finger Touchpad Gestures, Animations, Themes, Desktop Icons & Spacing).
- **Native Multi-Finger Touchpad Gestures, Hover Effects & Animations**: 3- & 4-finger swipe/pinch gestures dispatched directly by our Rust Wayland compositor (`libinput`), luminous Launcher icon hover lift/glow, smooth Compiz Glide/Zoom/Fade animations, and working Session Manager power controls (Log Out, Suspend, Restart, Shut Down).
- **Compact Settings App (7.8.1) & Wallpaper Chameleon Sync**: Tightened `unity-control-center 7.8.1` fitting cleanly on 1366×768 displays without unnecessary scrollbars, updated `unity 7.8.1` Details branding, and automatic wallpaper/accent-color sync (`unity-78-bghash-sync`).

---

## Repository Structure

```text
Unity_7.8/
├── unity/                 # Core Unity 7.8 shell (Compiz plugin, Dash, HUD, Launcher, Panel)
├── unity-control-center/  # Legacy Unity Settings app updated for modern system libraries
├── indicators/            # Full panel indicator suite & HUD service sources
├── scopes/                # Multi-threaded scope daemon, Vala host, Home order shim, music player, cleaner, icons & .scope files
├── apps/                  # Native Unity 7.8.1 apps (Files + Desktop backend, Clock, Calculator, Tweak Tool, Gestures)
├── wayland-rs/            # Memory-safe Rust Wayland compositor (Smithay 0.7 + DRM/KMS + DMA-BUF v4 GLAMOR host-Unity & native shell)
├── wayland/               # LightDM Wayland session launcher & desktop entry (`Unity 7.8 (Wayland)`)
├── session/               # LightDM X11 xsession (`Unity 7.8`), Compiz/session launchers, autostart overrides, and systemd units
├── scripts/               # Dependency installer, unified build script, and LightDM session installer
└── docs/                  # Detailed architecture, scopes reference, and build documentation
```

---

## Quick Start (Ubuntu 26.10+)

```bash
# 1. Install build dependencies and prepare /opt/unity-7.8
sudo ./scripts/install-build-deps.sh

# 2. Build all components into /opt/unity-7.8 (Unity 7.8, Control Center, Indicators, Scopes, Shims)
./scripts/build-all.sh

# 3. Install the isolated Unity 7.8 LightDM session and unity-78-* systemd user units
sudo ./scripts/install-session.sh
```

Log out and select **Unity 7.8** in LightDM. Your Host Ubuntu Unity desktop (`/usr`) and Bleeding Edge Unity 7 Legacy (`/opt/unity-legacy`) sessions remain completely untouched.

---

## Documentation

- [3-Way Release & Isolation Strategy](docs/WORKFLOW.md)
- [Architecture & Isolation Model](docs/ARCHITECTURE.md)
- [Dash Scopes, Specifiers, Filters & Privacy Cleaner](docs/SCOPES.md)
- [Building & Troubleshooting Guide](docs/BUILDING.md)

---

## Privacy & Credentials

- **Zero API keys or secrets** are stored or required anywhere in this repository.
- All online lenses use free, public, account-free endpoints.
- Search and Preview data are strictly ephemeral in RAM and automatically flushed when the Dash or Preview closes.

## License

Core Unity shell, indicators, and Control Center components remain under their respective GPLv3 / LGPLv3 licenses (Canonical Ltd. & contributors). Unity 7.8 additions and unified tooling are licensed under GPL-3.0-or-later.
