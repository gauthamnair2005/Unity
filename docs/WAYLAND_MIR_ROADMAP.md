# Unity 7.8.1 — Wayland Architecture (Memory-Safe Rust Compositor + 100% Real Unity 7.8 Reuse)

**Unity 7.8 (Wayland)** runs both **Unity 7.8 (X11)** and **Unity 7.8 (Wayland)** from the **same unified source repository**, with **zero `Xorg`**, **zero `labwc`**, and **zero Lomiri**.

---

## Live Architecture (`unity-compositor --drm --host-unity`)

Instead of rewriting 250,000+ lines of Compiz/Nux/Unity UI from scratch (which breaks authentic hover/accordion animations, real panel indicators, Global AppMenus, HUD, and legacy X11 apps), our memory-safe Rust Wayland compositor (`wayland-rs/`, built on **Smithay 0.7.1**) drives the display hardware and input natively on Wayland and hosts the **100% real, unmodified `/opt/unity-7.8/` C++ Unity 7.8 stack** over hardware-accelerated fullscreen **GLAMOR `Xwayland`**:

| Layer | Implementation |
| :--- | :--- |
| **Display & GPU KMS** | Rust `unity-compositor` (`DrmDevice` + `GbmDevice` + `EGLDisplay` + `GlesRenderer` + `DrmCompositor` VBlank sync + `LibSeatSession`) |
| **Zero-Copy Hardware GLAMOR** | `ImportEgl::bind_wl_display` + `zwp_linux_dmabuf_v1` v4 GPU feedback (`DmabufFeedbackBuilder` with DRM render node) + `wp_viewporter` (`ViewporterState`) |
| **Hosted Display Server** | Rootful fullscreen `Xwayland :<N> -br -fullscreen -geometry WxH -glamor gl -noreset -auth <0600-xauth>` with `direct rendering: Yes` & `GLX_EXT_texture_from_pixmap` |
| **Pointer & Cursors** | Native `SeatHandler::cursor_image` rendering live `Xwayland` cursor surfaces (`CursorImageStatus::Surface`) with DMZ-White fallback on DRM/KMS |
| **Native 3- & 4-Finger Gestures** | Rust `LibinputInputBackend` swipe/pinch recognizers dispatching directly to real Compiz & Unity 7.8 D-Bus (`Expo`, `Scale`, `Wall`, `Show Desktop`, `Dash.Toggle`) |
| **Desktop Shell, Panel, HUD & Dash** | **100% real `/opt/unity-7.8/` C++ binaries** — Compiz + Nux (`libunityshell.so`), authentic hover/launcher animations, `unity-panel-service`, all 11 real compiled indicators (including Power Brightness slider, Sound + Dash Music controls, Network), Global AppMenu, HUD, Dash + all 12 multi-threaded scopes, Control Center 7.8.1, and all X11 & Wayland apps |

---

## Modes & Testing

- **Default LightDM Wayland session**: `/opt/unity-7.8/bin/unity-7.8-wayland-session` → `exec /opt/unity-7.8/bin/unity-compositor --drm --host-unity`
- **Nested Wayland test window**: `unity-compositor --nested --host-unity`
- **Experimental Pure-Rust Shell (no Xwayland)**: `unity-compositor --drm --native-shell` or `unity-compositor --nested --native-shell`

---

## Gradual Rustification & Full Native Wayland Migration Plan

See **[RUST_MUA_WAYLAND_ROADMAP.md](RUST_MUA_WAYLAND_ROADMAP.md)** for the full phased roadmap covering:
- **`rust/mua-rs/`** — Native Rust MUA SDK crates (`mua-chameleon`, `mua-theme`, `mua-widgets`, `mua-wayland`) delivering 100% identical Unity 7.8 Chameleon Glass UI
- **MUA Studio (`unity-mua-studio`)** — Full-fledged MUA SDK & IDE app for Rust and Python MUA development
- **Gradual XWayland → Rootless XWayland → Full Native Wayland** migration of `unity-compositor` with zero visual regression

---

> **AI-Assisted Development Note:** The Rust Wayland compositor (`wayland-rs/`) and this roadmap were created with AI-generated assistance guided by a structured architectural roadmap, deliberate human prompts, and iterative inputs, and have been thoroughly checked and tested on live DRM/KMS and nested sessions.
