#!/usr/bin/env bash
# Installs the self-contained Unity 7.8 build (optionally from STAGE_DIR),
# LightDM session (/usr/share/xsessions/unity-7.8.desktop), and unity-78-* systemd units.
# Runs cleanly alongside Host Ubuntu Unity (/usr) and Bleeding Edge Unity Legacy (/opt/unity-legacy).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PREFIX="${PREFIX:-/opt/unity-7.8}"
STAGE_DIR="${STAGE_DIR:-/tmp/unity-7.8-stage}"
TARGET_USER="${SUDO_USER:-$USER}"
TARGET_HOME="$(getent passwd "$TARGET_USER" | cut -d: -f6)"

# If pre-built staged prefix exists, deploy it into /opt/unity-7.8
if [ -d "$STAGE_DIR$PREFIX" ]; then
  echo "Deploying pre-built Unity 7.8 from $STAGE_DIR$PREFIX -> $PREFIX ..."
  mkdir -p "$PREFIX"
  rsync -a --delete "$STAGE_DIR$PREFIX/" "$PREFIX/"
fi

install -d "$PREFIX/bin" "$PREFIX/libexec" "$PREFIX/etc/compizconfig"
install -m 755 "$ROOT/session/unity-7.8-session" "$PREFIX/bin/unity-7.8-session"
install -m 755 "$ROOT/session/unity-7.8-compiz-launcher" "$PREFIX/libexec/unity-7.8-compiz-launcher"
install -m 644 "$ROOT/session/unity-7.8.conf" "$PREFIX/etc/compizconfig/config"
install -m 644 "$ROOT/session/unity-7.8.ini" "$PREFIX/etc/compizconfig/unity-7.8.ini"

if id "$TARGET_USER" >/dev/null 2>&1; then
  chown -R "$TARGET_USER:$TARGET_USER" "$PREFIX"
fi

# LightDM session entry (distinct from Host 'unity.desktop' and Bleeding Edge 'unity-legacy.desktop')
install -d /usr/share/xsessions
install -m 644 "$ROOT/session/unity-7.8.desktop" /usr/share/xsessions/unity-7.8.desktop

# Dedicated unity-78-* systemd user units
install -d /usr/lib/systemd/user /usr/lib/systemd/user/unity-78-scope-home.service.d
install -m 644 "$ROOT/session/systemd"/unity-78-*.service /usr/lib/systemd/user/
install -m 644 "$ROOT/session/systemd"/unity-78-session.target /usr/lib/systemd/user/
install -m 644 "$ROOT/session/systemd/unity-78-scope-home.service.d/order.conf" \
  /usr/lib/systemd/user/unity-78-scope-home.service.d/order.conf

# Enable all unity-78-* units under unity-78-session.target for TARGET_USER
if [ -n "$TARGET_HOME" ]; then
  WANTS="$TARGET_HOME/.config/systemd/user/unity-78-session.target.wants"
  install -d -o "$TARGET_USER" -g "$TARGET_USER" "$WANTS"
  for unit in "$ROOT/session/systemd"/unity-78-*.service; do
    base="$(basename "$unit")"
    ln -sf "/usr/lib/systemd/user/$base" "$WANTS/$base"
  done
  chown -h "$TARGET_USER:$TARGET_USER" "$WANTS"/*
fi

echo "Unity 7.8 installed cleanly to $PREFIX with LightDM session 'Unity 7.8'!"
