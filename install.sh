#!/usr/bin/env bash
# Unity 7.8 One-Command Standalone Installer (Bare-Bones Server Ready)
# Usage:
#   sudo ./install.sh                  # Full install: deps + build + session
#   sudo ./install.sh --deps-only      # Only install system dependencies
#   ./install.sh --build-only          # Only build into PREFIX (/opt/unity-7.8)
#   sudo ./install.sh --install-only   # Only deploy session, systemd units & DM entries
#   sudo ./install.sh --no-wayland     # Skip Rust Wayland compositor (X11-only)
#   sudo ./install.sh --no-dm          # Skip LightDM installation
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${PREFIX:-/opt/unity-7.8}"
DO_DEPS=1
DO_BUILD=1
DO_INSTALL=1
export BUILD_WAYLAND="${BUILD_WAYLAND:-1}"
export INSTALL_WAYLAND_DEPS="${INSTALL_WAYLAND_DEPS:-1}"
export INSTALL_DM="${INSTALL_DM:-1}"

for arg in "$@"; do
  case "$arg" in
    --deps-only) DO_BUILD=0; DO_INSTALL=0 ;;
    --build-only) DO_DEPS=0; DO_INSTALL=0 ;;
    --install-only) DO_DEPS=0; DO_BUILD=0 ;;
    --no-wayland) BUILD_WAYLAND=0; INSTALL_WAYLAND_DEPS=0 ;;
    --no-dm) INSTALL_DM=0 ;;
    --prefix=*) PREFIX="${arg#--prefix=}" ;;
    -h|--help)
      sed -n '2,9p' "$0"
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 1
      ;;
  esac
done

export PREFIX

if [ "$DO_DEPS" = "1" ]; then
  echo ">>> [Step 1/3] Installing standalone bare-bones dependencies..."
  "$ROOT/scripts/install-build-deps.sh"
fi

if [ "$DO_BUILD" = "1" ]; then
  echo ">>> [Step 2/3] Building Unity 7.8 standalone desktop -> $PREFIX..."
  if [ -n "${SUDO_USER:-}" ] && [ "$(id -u)" -eq 0 ]; then
    mkdir -p "$PREFIX"
    chown -R "$SUDO_USER:$SUDO_USER" "$PREFIX"
    su - "$SUDO_USER" -c "PREFIX='$PREFIX' BUILD_WAYLAND='$BUILD_WAYLAND' '$ROOT/scripts/build-all.sh'"
  else
    "$ROOT/scripts/build-all.sh"
  fi
fi

if [ "$DO_INSTALL" = "1" ]; then
  echo ">>> [Step 3/3] Installing session, systemd units, and Display Manager entries..."
  "$ROOT/scripts/install-session.sh"
fi

echo ""
echo "================================================================"
echo " Unity 7.8 Standalone Desktop installation complete!"
echo " - Installed prefix : $PREFIX"
echo " - Sessions         : Unity 7.8 (Wayland) & Unity 7.8 (X11)"
echo " - Reboot or start LightDM to log in to Unity 7.8."
echo "================================================================"
