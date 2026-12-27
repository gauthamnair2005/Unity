# Building & Installing Unity 7.8

## Prerequisites

- Ubuntu 26.10 (or compatible Debian/Ubuntu release with Compiz 0.9.14+, Nux 4.0, GTK 3.24, GLib 2.80+, Vala 0.56+, Python 3.10+, GStreamer 1.0)
- LightDM display manager (recommended for X11 Unity sessions)

## Step 1: Install Build Dependencies

```bash
sudo ./scripts/install-build-deps.sh
```

This installs all required CMake, Autotools, Vala, Compiz, Nux, GTK3, GStreamer, and NetworkManager development packages and prepares `/opt/unity-7.8` owned by your user so compilation does not require root.

## Step 2: Build Everything

```bash
./scripts/build-all.sh
```

By default, binaries and assets are built into `./build` and installed into `/opt/unity-7.8` (override with `PREFIX=/custom/path ./scripts/build-all.sh`).

### Components Built
1. **Unity 7.8 Shell (`unity/`)**: CMake + Ninja build of `libunityshell.so`, `unity-panel-service`, and Unity Core libraries (with Host OS Logo auto-detection).
2. **Legacy Unity Control Center (`unity-control-center/`)**: Autotools build of `unity-control-center` and all settings panels.
3. **Panel Indicators & HUD (`indicators/`)**: Autotools & CMake builds of `hud`, `indicator-application`, `indicator-appmenu`, `indicator-bluetooth`, `indicator-datetime`, `indicator-keyboard`, `indicator-notifications`, `indicator-power` (with brightness slider), `indicator-printers`, `indicator-session`, `indicator-sound` (with Dash music controls), plus `indicator-network`.
4. **Scopes & Shims (`scopes/`)**:
   - `unity-78-scope-host` (Vala compiled binary)
   - `libunity-78-home-order.so` (Home Dash hierarchy shim)
   - `unity-78-scope-daemon`, `unity-78-scope-backend.py`, `unity-78-music-player`, `unity-78-dash-cleaner`, `unity-78-dash-clean`, `unity-78-bghash-sync`
   - All `.scope` definitions and `provider-*.svg` icons

## Step 3: Install LightDM Session & Systemd Units

```bash
sudo ./scripts/install-session.sh
```

This installs:
- `/usr/share/xsessions/unity-7.8.desktop` (visible in LightDM)
- `/usr/lib/systemd/user/unity-78-*` and user drop-in `unity-78-scope-home.service.d/order.conf`
- Session launchers into `/opt/unity-7.8/bin/`

## Verification After Login

```bash
# Check all Unity 7.8 services are active
systemctl --user list-units "unity-legacy*"

# Verify Unix socket scope daemon is running
ls -la "$XDG_RUNTIME_DIR/unity-78-scopes.sock"
```

---

> **AI-Assisted Development Note:** This build guide and the Unity 7.8 build/installation scripts were developed with AI-generated assistance guided by a clear roadmap, deliberate prompts, and human inputs, and have been thoroughly checked and validated with automated standalone audits (`scripts/verify-standalone.sh`).
