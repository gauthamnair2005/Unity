# Unity 7.8 — Unified Classic Unity Desktop for Modern Ubuntu (26.10+)

**Unity 7.8** brings the classic Unity 7 desktop experience—Compiz shell, HUD with global app menu, multi-lens Dash, own Control Center, and full panel indicator suite—to modern Ubuntu (26.10+) in a **100% self-contained `/opt/unity-7.8` prefix**, running cleanly alongside Host Ubuntu Unity (`/usr`) and Bleeding Edge Unity Legacy (`/opt/unity-legacy`).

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
- **Classic Settings & Wallpaper Chameleon Sync**: Legacy `unity-control-center` mapped to modern Ubuntu 26.10 libraries plus automatic wallpaper/accent-color synchronization (`unity-legacy-bghash-sync`).

---

## Repository Structure

```text
Unity_7.8/
├── unity/                 # Core Unity 7.8 shell (Compiz plugin, Dash, HUD, Launcher, Panel)
├── unity-control-center/  # Legacy Unity Settings app updated for modern system libraries
├── indicators/            # Full panel indicator suite & HUD service sources
├── scopes/                # Multi-threaded scope daemon, Vala host, Home order shim, music player, cleaner, icons & .scope files
├── session/               # LightDM xsession, Compiz/session launchers, and systemd user units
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
