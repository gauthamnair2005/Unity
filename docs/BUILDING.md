# Building & Installing Unity 7.8

## Prerequisites

- Ubuntu 26.10 (or compatible Debian/Ubuntu release with Compiz 0.9.14+, Nux 4.0, GTK 3.24, GLib 2.80+, Vala 0.56+, Python 3.10+, GStreamer 1.0)
- LightDM display manager (recommended for X11 Unity sessions)

## Step 1: Install Build Dependencies

```bash
sudo ./scripts/install-build-deps.sh
```

This installs all required CMake, Autotools, Vala, Compiz, Nux, GTK3, GStreamer, and NetworkManager development packages and prepares `/opt/unity-legacy` owned by your user so compilation does not require root.

## Step 2: Build Everything

```bash
./scripts/build-all.sh
```

By default, binaries and assets are built into `./build` and installed into `/opt/unity-legacy` (override with `PREFIX=/custom/path ./scripts/build-all.sh`).

### Components Built
1. **Unity 7.8 Shell (`unity/`)**: CMake + Ninja build of `libunityshell.so`, `unity-panel-service`, and Unity Core libraries (with Host OS Logo auto-detection).
2. **Legacy Unity Control Center (`unity-control-center/`)**: Autotools build of `unity-control-center` and all settings panels.
3. **Panel Indicators & HUD (`indicators/`)**: Autotools & CMake builds of `hud`, `indicator-application`, `indicator-appmenu`, `indicator-bluetooth`, `indicator-datetime`, `indicator-keyboard`, `indicator-notifications`, `indicator-power` (with brightness slider), `indicator-printers`, `indicator-session`, `indicator-sound` (with Dash music controls), plus `indicator-network`.
4. **Scopes & Shims (`scopes/`)**:
   - `unity-legacy-scope-host` (Vala compiled binary)
   - `libunity-legacy-home-order.so` (Home Dash hierarchy shim)
   - `unity-legacy-scope-daemon`, `unity-legacy-scope-backend.py`, `unity-legacy-music-player`, `unity-legacy-dash-cleaner`, `unity-legacy-dash-clean`, `unity-legacy-bghash-sync`
   - All `.scope` definitions and `provider-*.svg` icons

## Step 3: Install LightDM Session & Systemd Units

```bash
sudo ./scripts/install-session.sh
```

This installs:
- `/usr/share/xsessions/unity-legacy.desktop` (visible in LightDM)
- `/usr/lib/systemd/user/unity-legacy-*` and user drop-in `unity-legacy-scope-home.service.d/order.conf`
- Session launchers into `/opt/unity-legacy/bin/`

## Verification After Login

```bash
# Check all Unity 7.8 services are active
systemctl --user list-units "unity-legacy*"

# Verify Unix socket scope daemon is running
ls -la "$XDG_RUNTIME_DIR/unity-legacy-scopes.sock"
```
