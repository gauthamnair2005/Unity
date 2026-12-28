# Unity 7.8 — Gradual Rustification & Full Native Wayland Roadmap

This roadmap defines the **incremental, zero-regression** migration of Unity 7.8 from Python/C++ over hosted XWayland to a **100% memory-safe Rust desktop & MUA suite running on full native Wayland**, while preserving **100% identical Unity 7.8 + MUA Chameleon Glass UI** at every single commit.

> **Core Principle:** Never rush a big-bang rewrite. Build pixel-identical Rust foundation crates first (`rust/mua-rs/`), verify 1:1 visual parity against the Python MUA SDK, migrate one component at a time, and transition `unity-compositor` from rootful XWayland → hybrid native Wayland + rootless XWayland → full native Wayland shell with zero visual regression.

---

## Track A — Gradual Rustification (`rust/mua-rs/`)

### Stage 1: Rust MUA SDK Foundation Crates *(Implemented — Foundation Live)*
Located in `rust/mua-rs/`:
1. **`mua-chameleon`** — 1:1 port of Unity 7 `BGHash::MatchColor` (12-color Aubergine/Chameleon palette), `_GNOME_BACKGROUND_REPRESENTATIVE_COLORS` reader, `tweak.json` live atomic-save watcher, adaptive Chameleon accent derivation, and luminance contrast detection.
2. **`mua-wayland`** — Display backend abstraction (`DisplayBackend::X11 | XWayland | Wayland`) that sets `_UNITY_MUA_GLASS` / `_UNITY_MUA_RADIUS` / `_UNITY_MUA_CLIP_H` on X11/XWayland AND automatically switches to native Wayland blur & `gtk-layer-shell` protocols under pure Wayland — zero app code changes needed when moving from XWayland to native Wayland.
3. **`mua-theme`** — 1:1 port of `MUA_CSS`, dynamic `@mua_accent` live CSS re-injection, and GPU-first `paint_mua_glass` (zero-CPU clear over Compiz/Wayland GPU backdrop blur + software Cairo fallback with `dash_sheen.png`, 1px white inner hairline, outer rim, and rounded corners).
4. **`mua-widgets`** — Full declarative GTK3/Cairo widget library in Rust matching Python `mua` 1:1:
   - `MuaApplication`, `MuaWindow` (frameless Dash SVG Close/Min/Max buttons, Top Panel merge, drag-move, cubic ease-out open fade animation)
   - `MuaGlassCard`, `MuaSectionHeader`, `MuaSearchBar`, `MuaSwitchRow`, `MuaSliderRow`, `MuaComboRow`
   - `MuaTile`, `MuaTileGrid`, `MuaLensBar` (authentic Dash white triangle pip), `MuaDialog`, `MuaToast`
5. **`mua-showcase`** (`examples/mua-showcase`) — Native compiled Rust MUA reference binary validating 100% visual & behavioral parity.
6. **MUA Studio (`unity-mua-studio`)** — Full-fledged MUA SDK & IDE app with `GtkSourceView 4` syntax-highlighted editor, embedded `Vte` terminal, New Rust/Python MUA App Wizard, live UI Component Gallery with code snippet insertion, one-click `cargo check`/`cargo build`/`cargo run`, and Migration Readiness Inspector.

### Stage 2: Low-Risk Daemons & Telemetry Port *(Next)*
Port background daemons & high-frequency polling components first (biggest CPU/RAM wins, minimal UI surface):
- `unity-78-media-monitor` → Rust (`zbus` + `udisks2` + `mua-widgets` glass prompt)
- `unity-78-osk` → Rust (`mua-widgets` + `mua-wayland` layer-shell / XTest input)
- `unity-78-bghash-sync` & `unity-78-wellbeing` → Rust (`zbus` + `image` fast sampler)
- `unity-task-manager` → Rust (`mua-widgets` + direct `/proc`, DRM RC6, `/proc/[pid]/fdinfo` GPU telemetry)

### Stage 3: Core Shell Popups & Desktop Applets
- `unity-78-panel-shell` (Control Center, Notification Center, OSD bubbles, Top Panel pills, Show Desktop Peek, MPRIS2 Now Playing) → Rust (`mua-widgets` + `mua-wayland` + `zbus`)
- `unity-polkit-agent`, `unity-run`, `unity-78-clipboard-emoji` → Rust

### Stage 4: Core MUA Productivity Suite
Gradually port flagship MUA apps one by one (each verified side-by-side against Python MUA):
1. `unity-clock`, `unity-notes`, `unity-archiver`
2. `unity-files` + `unity-file-dialog` + `unity-desktop`
3. `unity-photos`, `unity-document-viewer`, `unity-music`, `unity-media-player` (Videos)
4. `unity-disks`, `unity-connectivity`, `unity-sound-recorder`, `unity-camera`
5. `unity-control-center` (System Settings) & `unity-software`
6. `unity-mua-studio` (self-hosted Rust port once `mua-widgets` adds `sourceview` + `vte` wrappers!)

---

## Track B — Gradual Upgrade: XWayland → Full Native Wayland (100% Same UI)

Today's `unity-compositor --drm --host-unity` (`wayland-rs/`, Smithay 0.7) already drives DRM/KMS, GBM, EGL, GLES2, `zwp_linux_dmabuf_v1` v4, and `libinput` 3/4-finger gestures natively in Rust while hosting Compiz + Unity 7.8 inside rootful GLAMOR XWayland.

### Phase W1: Clean GPU & Hybrid Protocol Readiness *(Active)*
- Consistent `XDG_SESSION_TYPE` / `LIBVA_DRIVER_NAME` / `MOZ_X11_EGL` / DMABUF GPU pipeline (4K hardware VA-API decode in browsers & GStreamer).
- Every `mua-rs` app uses `mua-wayland` so it automatically adapts between X11/XWayland and native Wayland with zero app-level changes.

### Phase W2: Native Wayland GPU Backdrop Blur Shader in `unity-compositor`
- Add a dual-pass Kawase/Gaussian GLES2 blur shader + Unity 7 `BGHash` OVERLAY blend + `dash_sheen.png` specular pass inside `wayland-rs/src/drm_backend.rs` (matching Compiz's `paintMuaBackdropBlur` pixel-for-pixel).
- Expose `org_kde_kwin_blur_manager` + custom `unity_mua_glass_v1` Wayland protocol so native Wayland `mua-rs` apps get identical live GPU Chameleon blurred glass!

### Phase W3: Hybrid Rootless XWayland + Native Wayland Clients
- Switch `unity-compositor` from rootful fullscreen XWayland to **rootless XWayland** (`Xwayland -rootless`):
  - Native Wayland apps (Firefox with `MOZ_ENABLE_WAYLAND=1`, Chromium Ozone Wayland, all `mua-rs` apps, GStreamer/Vulkan apps) talk **directly** to `unity-compositor` over `xdg-shell` + `zwp_linux_dmabuf_v1` (zero X11 roundtrips, true per-monitor HiDPI fractional scaling, direct scanout for fullscreen 4K video!).
  - Legacy X11 apps continue running seamlessly as rootless XWayland surfaces with identical Unity window decorations and global menus.

### Phase W4: Full Native Rust Wayland Unity 7.8 Shell (100% Identical UI)
- Port each Unity 7.8 shell component into native `unity-compositor` Wayland layer surfaces (matching Compiz/Nux 1:1):
  1. **Top Panel + Global AppMenu + Chameleon Window Merge** (`wlr-layer-shell` top anchored + `com.canonical.AppMenu.Registrar` D-Bus)
  2. **Left Launcher + Authentic Hover/Accordion Physics + Neutral-Logo Hue Algorithm**
  3. **Application Dash + All 12 Scopes + HUD (`Alt`)**
  4. **Window Spread (`Super+W`), Expo (`Super+S`), Snap Layouts & Magic Lamp / Glide / Fade Compositor Animations**
  5. **Control Center, Notification Center, Peek Strip & OSK** (native `wlr-layer-shell` surfaces from `mua-rs`)
- Retire Compiz/X11 shell dependency cleanly once every visual detail, animation curve, and shortcut passes 1:1 side-by-side verification — keeping optional rootless XWayland strictly for third-party X11 compatibility!
