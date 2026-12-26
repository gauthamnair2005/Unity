# Unity 7.8 → Wayland / Mir Migration Roadmap (Zero Lomiri, 100% Unity 7 UI)

Unity 7.8 is designed for a **staged, non-disruptive migration** from X11/Compiz to a native **Wayland / Mir (`libmiral`)** desktop while preserving **100% of classic Unity 7's visual design and workflow** — Top Global Menu Panel, Left Launcher with Host OS Logo, HUD (`Alt`), Multi-Threaded Keyless Dash & Scopes, and Ambiance/Radiance aesthetics — **without adopting Lomiri or Ubuntu Touch UI paradigms**.

---

## Core Architectural Principle

Every new component in Unity 7.8 avoids Xlib/X11-only APIs and communicates over **display-server-agnostic D-Bus / Unix sockets / Wayland protocols**:

| Subsystem | X11 (Unity 7.8 Today) | Wayland / Mir Target | Reuse % |
| :--- | :--- | :--- | :---: |
| **Dash Scopes Daemon** (`unity-78-scope-daemon` + `unity-78-scope-backend.py`) | Unix socket (`$XDG_RUNTIME_DIR/unity-78-scopes.sock`) | Identical (zero X11 deps) | **100%** |
| **In-Dash Music Player & Cleaner** (`unity-78-music-player`, `unity-78-dash-cleaner`) | GStreamer + MPRIS2 + D-Bus | Identical (zero X11 deps) | **100%** |
| **Panel Indicators & HUD** (`indicator-*`, `hud-service`) | D-Bus (`com.canonical.indicator.*`, `com.canonical.hud`) | Identical (zero X11 deps) | **100%** |
| **Native Apps** (`unity-files`, `unity-clock`, `unity-calculator`) | GTK3 (X11 backend) | GTK3 (native Wayland backend) | **100%** |
| **Desktop & Wallpaper Backend** (`unity-desktop`) | GTK3 `GDK_WINDOW_TYPE_HINT_DESKTOP` | GTK3 + **`libgtk-layer-shell`** (`LAYER_BACKGROUND`) — **already compiled in!** | **100%** |
| **Control Center** (`unity-control-center` 7.8.0) | GTK3 | GTK3 Wayland + Mir display/input IPC | **95%** |
| **Shell / Compositor** (`compiz` + `libunityshell.so`) | Compiz 0.9 + Nux (X11/GLX) | **`unity-mir-compositor`** (`libmiral` 5.8 / Mir 2.28 + `zwlr_layer_shell_v1` + `Xwayland`) | Phase 2 |

---

## Migration Phases

### Phase 1 — Display-Server-Independent Core & Native Apps (**Completed in Unity 7.8**)
- Built native GTK3/GIO **`unity-files`**, **`unity-desktop`**, **`unity-clock`**, and **`unity-calculator`** with zero Xlib dependencies.
- Linked **`unity-desktop`** directly against **`libgtk-layer-shell-0`**:
  - Under X11 (`Unity 7.8`), it binds as `GDK_WINDOW_TYPE_HINT_DESKTOP`.
  - Under Mir / Wayland, `GtkLayerShell.is_supported()` automatically activates `GTK_LAYER_SHELL_LAYER_BACKGROUND` anchored to all four monitor edges (`exclusive_zone = -1`), rendering the wallpaper and desktop icon grid natively without Xwayland!
- Decoupled all 12 Dash scopes, provider icons, on-demand hydration, and GStreamer music playback into standalone Unix-socket/D-Bus daemons.

### Phase 2 — Native Mir (`libmiral`) Compositor + Layer-Shell Chrome (Next Milestone)
- Build a dedicated **`unity-mir-compositor`** binary against Ubuntu 26.10's **`libmiral-dev` (Mir 2.28)**:
  - Enables `zwlr_layer_shell_v1`, `xdg_shell`, `wlr_foreign_toplevel_management_v1`, `ext_session_lock_v1`, and rootless **`Xwayland`** for legacy X11 apps.
  - Implements Unity 7 server-side decorations (classic Ambiance/Radiance titlebars & window buttons), Expo workspace overview, Grid snapping (`Ctrl+Alt+Numpad`), and window spread (`Super+W`).
- Build three thin GTK3 + `libgtk-layer-shell` Wayland shell surfaces reusing **all existing Unity 7.8 backends**:
  1. **`unity-panel-wl`** (`LAYER_TOP`, top edge, 24px exclusive zone): embeds `unity-panel-service` indicators + Global AppMenu (`com.canonical.AppMenu.Registrar`) + maximized window controls.
  2. **`unity-launcher-wl`** (`LAYER_TOP`, left edge, 48–64px exclusive zone): dynamic Host OS Logo button, pinned `.desktop` apps, running window tracking via `wlr-foreign-toplevel-management`, Trash, and wallpaper-adaptive chameleon tinting (`unity-78-bghash-sync`).
  3. **`unity-dash-wl`** (`LAYER_OVERLAY`, full/half-screen translucent overlay): talks directly to `$XDG_RUNTIME_DIR/unity-78-scopes.sock` + `unity-78-music-player` + `hud-service` (`Alt` HUD overlay).

### Phase 3 — Full Wayland Parity & Session Side-by-Side
- Register `/usr/share/wayland-sessions/unity-7.8-mir.desktop` alongside X11 `/usr/share/xsessions/unity-7.8.desktop`, isolated under its own `unity-78-mir-*` systemd target so switching sessions never affects X11 Unity 7.8, Bleeding Edge Legacy, or Host Ubuntu Unity.
