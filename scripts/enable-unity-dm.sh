#!/usr/bin/env bash
# Universal switcher to enable Unity 7.8's standalone Display Manager (`unity-dm`)
# in place of LightDM / GDM / SDDM, or restore the previous display manager cleanly.
set -euo pipefail

if [ "$(id -u)" -ne 0 ]; then
  echo "Please run as root: sudo $0 [--enable|--restore <dm-service>]"
  exit 1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PREFIX="${PREFIX:-/opt/unity-7.8}"
ACTION="${1:---enable}"

case "$ACTION" in
  --enable|enable)
    install -d "$PREFIX/sbin" "$PREFIX/libexec" "$PREFIX/bin" "$PREFIX/etc" /etc/pam.d /etc/systemd/system
    install -m 755 "$ROOT/display-manager/unity-dm" "$PREFIX/sbin/unity-dm"
    install -m 755 "$ROOT/display-manager/unity-78-greeter" "$PREFIX/libexec/unity-78-greeter"
    install -m 755 "$ROOT/display-manager/unity-dm-ctl" "$PREFIX/bin/unity-dm-ctl"
    if [ ! -f "$PREFIX/etc/unity-dm.conf" ]; then
      install -m 644 "$ROOT/display-manager/unity-dm.conf" "$PREFIX/etc/unity-dm.conf"
    fi
    install -m 644 "$ROOT/display-manager/pam.d/unity-dm" /etc/pam.d/unity-dm
    install -m 644 "$ROOT/display-manager/unity-dm.service" /etc/systemd/system/unity-dm.service

    # Ensure unprivileged unity-dm greeter account exists (universal across distros)
    if ! id unity-dm >/dev/null 2>&1; then
      useradd --system --no-create-home --home-dir /run/unity-dm --shell /usr/sbin/nologin --comment "Unity 7.8 Display Manager" unity-dm 2>/dev/null || true
    fi

    # Disable other active display managers and point display-manager.service -> unity-dm
    for old_dm in lightdm gdm gdm3 sddm lxdm slim; do
      if systemctl is-enabled "${old_dm}.service" >/dev/null 2>&1; then
        echo "Disabling ${old_dm}.service ..."
        systemctl disable "${old_dm}.service" || true
      fi
    done
    systemctl daemon-reload
    systemctl enable -f unity-dm.service
    echo "Unity 7.8 Display Manager (unity-dm) is now enabled as the system display manager."
    echo "It will take effect on your next reboot (or switch immediately with: sudo systemctl restart display-manager.service)."
    ;;
  --restore|restore)
    TARGET_DM="${2:-lightdm}"
    systemctl disable unity-dm.service 2>/dev/null || true
    systemctl enable -f "${TARGET_DM}.service"
    systemctl daemon-reload
    echo "Restored ${TARGET_DM}.service as the system display manager."
    ;;
  *)
    echo "Usage: sudo $0 [--enable | --restore <lightdm|gdm3|sddm>]"
    exit 1
    ;;
esac
