#!/usr/bin/env bash
# Enable Union (Pure-Wayland Display Manager for Unity 7.8) as the system display manager.
# Run as root (e.g. `sudo /opt/unity-7.8/share/union/enable-union.sh`).
set -euo pipefail

PREFIX="${PREFIX:-/opt/unity-7.8}"

if [ "$(id -u)" -ne 0 ]; then
  echo "Please run as root: sudo $0" >&2
  exit 1
fi

install -m 644 "${PREFIX}/share/union/union.service" /etc/systemd/system/union.service
install -m 644 "${PREFIX}/share/union/pam-union" /etc/pam.d/union
install -d /etc/union
if [ ! -f /etc/union/union.conf ]; then
  install -m 644 "${PREFIX}/etc/union.conf" /etc/union/union.conf
fi
install -d /usr/share/wayland-sessions
if [ -f "${PREFIX}/share/wayland-sessions/unity-7.8-unite.desktop" ]; then
  install -m 644 "${PREFIX}/share/wayland-sessions/unity-7.8-unite.desktop" /usr/share/wayland-sessions/unity-7.8-unite.desktop
fi

systemctl daemon-reload
for dm in lightdm gdm gdm3 sddm lxdm unity-dm; do
  systemctl disable "${dm}.service" 2>/dev/null || true
done
systemctl enable union.service

echo "Union Pure-Wayland Display Manager enabled! Reboot (or switch VT) to log in via Union + Unite."
