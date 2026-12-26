#!/usr/bin/env bash
# Installs the isolated Unity 7.8 LightDM session and systemd user units
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PREFIX="${PREFIX:-/opt/unity-legacy}"
TARGET_USER="${SUDO_USER:-$USER}"
TARGET_HOME="$(getent passwd "$TARGET_USER" | cut -d: -f6)"

install -d "$PREFIX/bin" "$PREFIX/libexec" "$PREFIX/etc/compizconfig"
install -m 755 "$ROOT/session/unity-legacy-session" "$PREFIX/bin/unity-legacy-session"
install -m 755 "$ROOT/session/unity-legacy-compiz-launcher" "$PREFIX/libexec/unity-legacy-compiz-launcher"
install -m 644 "$ROOT/session/unity-legacy.conf" "$PREFIX/etc/compizconfig/config"
install -m 644 "$ROOT/session/unity-legacy.ini" "$PREFIX/etc/compizconfig/unity-legacy.ini"

# LightDM session entry
install -d /usr/share/xsessions
install -m 644 "$ROOT/session/unity-legacy.desktop" /usr/share/xsessions/unity-legacy.desktop

# Systemd user units
install -d /usr/lib/systemd/user /usr/lib/systemd/user/unity-legacy-scope-home.service.d
install -m 644 "$ROOT/session/systemd"/unity-legacy-*.service /usr/lib/systemd/user/
install -m 644 "$ROOT/session/systemd"/unity-legacy-session.target /usr/lib/systemd/user/
install -m 644 "$ROOT/session/systemd/unity-legacy-scope-home.service.d/order.conf" \
  /usr/lib/systemd/user/unity-legacy-scope-home.service.d/order.conf

# Enable all units under unity-legacy-session.target for TARGET_USER
if [ -n "$TARGET_HOME" ]; then
  WANTS="$TARGET_HOME/.config/systemd/user/unity-legacy-session.target.wants"
  install -d -o "$TARGET_USER" -g "$TARGET_USER" "$WANTS"
  for unit in "$ROOT/session/systemd"/unity-legacy-*.service; do
    base="$(basename "$unit")"
    ln -sf "/usr/lib/systemd/user/$base" "$WANTS/$base"
  done
  chown -h "$TARGET_USER:$TARGET_USER" "$WANTS"/*
fi

echo "Unity 7.8 LightDM session installed. Log out and select 'Unity 7 Legacy' in LightDM."
