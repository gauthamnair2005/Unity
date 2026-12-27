# Unity 7.8 Architecture

## 1. Prefix Isolation (`/opt/unity-7.8`)

Unity 7.8 installs all binaries, Compiz plugins, indicators, scopes, icons, and session helpers under `/opt/unity-7.8` (configurable via `PREFIX` in `scripts/build-all.sh`) and runs under a dedicated systemd user target (`unity-78-session.target`).

- **No Host Clobbering**: System binaries in `/usr` and any host Unity 7.7 / GNOME / Xfce session are never modified.
- **Scoped Environment**: `session/unity-7.8-session` exports `COMPIZ_PLUGIN_DIR`, `COMPIZ_METADATA_PATH`, `XDG_DATA_DIRS`, `LD_LIBRARY_PATH`, and `PATH` exclusively for the session lifetime and resets them cleanly on logout.

## 2. Core Shell & Host OS Logo Resolution

- **Compiz + Nux Shell (`unity/`)**: Compiles `libunityshell.so`, `unity-panel-service`, and Unity Core libraries with GCC 15 / CMake 4+ / GLib 2.90 compatibility.
- **Host OS Logo (`unity/launcher/HostLogoResolver.h`)**: Used by both `BFBLauncherIcon` and `HudLauncherIcon`. Resolution order:
  1. `LOGO=` field from `/etc/os-release` or `/usr/lib/os-release`
  2. Active GTK icon theme lookup (`<os-logo>`, `<os-logo>-icon`, `distributor-logo`, `start-here`)
  3. `/usr/share/pixmaps/<name>.{svg,png}`
  4. Fallback to the theme's `launcher_bfb` asset

## 3. Panel & Indicators (`indicators/`)

All panel applets run as isolated user systemd services under `unity-78-session.target`:
- **`indicator-appmenu` + `hud`**: Exports global menu bars and powers the Alt HUD.
- **`indicator-power`**: Includes a native screen brightness slider integrated directly inside the battery/power menu.
- **`indicator-sound`**: Connected via MPRIS2 (`org.mpris.MediaPlayer2.unitydashmusic`) to display live Dash music metadata, `[ ⏮ ⏸/▶ ⏭ ]` transport controls, and explicit Pause/Resume/Stop actions for background playback.
- **`indicator-network`**: Native Python/GTK3 `AppIndicator3` + `libnm` (`NM`) service providing Wi-Fi signal strength, Ethernet, and VPN menus without `libayatana-appindicator3` conflicts.
- **`indicator-datetime`, `indicator-bluetooth`, `indicator-keyboard`, `indicator-printers`, `indicator-notifications`, `indicator-session`, `indicator-application`**: Compiled from source against `/opt/unity-7.8`.

## 4. Multi-Threaded Scopes Pipeline (`scopes/`)

```text
Unity Dash (Nux)
   │
   ▼ D-Bus
unity-scope-home (+ libunity-78-home-order.so LD_PRELOAD hierarchy shim)
   │
   ▼ D-Bus (10 lightweight compiled Vala hosts: unity-78-scope-host)
   │
   ▼ Unix Domain Socket ($XDG_RUNTIME_DIR/unity-78-scopes.sock)
unity-78-scope-daemon (Python ThreadingMixIn)
   ├── Instant specifier short-circuit (<1 ms)
   ├── Per-scope generation debounce (cancels stale typing)
   ├── Request coalescing & ephemeral RAM cache
   ├── Provider 128×128 icon resolution & SVG fallbacks
   ├── Zero-preload search + click-time detail hydration (cmd="detail")
   └── SIGUSR1 cache wipe + gc.collect() on Dash close
```

## 5. Wallpaper & Accent Synchronization (`unity-78-bghash-sync`)

Mirrors `org.gnome.desktop.background` changes (from `unity-control-center` Appearance) to `picture-uri-dark` and `org.cinnamon.desktop.background` (when `nemo-desktop` manages desktop icons) and publishes `_GNOME_BACKGROUND_REPRESENTATIVE_COLORS` on the X11 root window so the Unity Launcher and Dash dynamically tint to match the wallpaper.

---

> **AI-Assisted Development Note:** This architecture document and the corresponding Unity 7.8 implementation were developed with AI-generated assistance under a structured roadmap, deliberate human prompts, and iterative inputs, and have been thoroughly checked and verified against live Unity 7.8 builds.
