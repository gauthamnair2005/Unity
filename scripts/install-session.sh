#!/usr/bin/env bash
# Installs the self-contained Unity 7.8 build (optionally from STAGE_DIR),
# Display Manager session entries, and standalone unity-78-* systemd user units.
# Works identically on a bare-bones server install OR alongside another DE.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PREFIX="${PREFIX:-/opt/unity-7.8}"
STAGE_DIR="${STAGE_DIR:-/tmp/unity-7.8-stage}"
TARGET_USER="${SUDO_USER:-$USER}"
TARGET_HOME="$(getent passwd "$TARGET_USER" | cut -d: -f6 || true)"
INSTALL_X11_SESSION="${INSTALL_X11_SESSION:-1}"

# If pre-built staged prefix exists, deploy it into PREFIX
if [ -d "$STAGE_DIR$PREFIX" ]; then
  echo "Deploying pre-built Unity 7.8 from $STAGE_DIR$PREFIX -> $PREFIX ..."
  mkdir -p "$PREFIX"
  rsync -a --delete "$STAGE_DIR$PREFIX/" "$PREFIX/"
fi

install -d "$PREFIX/bin" "$PREFIX/libexec" "$PREFIX/share/mua" "$PREFIX/etc/compizconfig" "$PREFIX/etc/xdg/autostart" "$PREFIX/lib/compiz" "$PREFIX/share/compiz"
if [ -f "$ROOT/themes/mua/mua.css" ]; then
  install -m 644 "$ROOT/themes/mua/mua.css" "$PREFIX/share/mua/mua.css"
fi
install -m 755 "$ROOT/session/unity-7.8-session" "$PREFIX/bin/unity-7.8-session"
install -m 755 "$ROOT/session/unity-7.8-compiz-launcher" "$PREFIX/libexec/unity-7.8-compiz-launcher"
install -m 755 "$ROOT/session/unity-78-session-manager" "$PREFIX/libexec/unity-78-session-manager"
install -m 755 "$ROOT/session/unity-78-settings-daemon" "$PREFIX/libexec/unity-78-settings-daemon"
install -m 755 "$ROOT/session/unity-78-media-keys" "$PREFIX/libexec/unity-78-media-keys"
install -m 755 "$ROOT/session/unity-78-wellbeing" "$PREFIX/libexec/unity-78-wellbeing"
install -d "$PREFIX/lib/unity-auth"
install -m 644 "$ROOT/apps/unity-auth/auth_dialog.py" "$PREFIX/lib/unity-auth/auth_dialog.py"
install -m 755 "$ROOT/apps/unity-auth/unity-polkit-agent" "$PREFIX/libexec/unity-polkit-agent"
install -m 755 "$ROOT/apps/unity-auth/unity-askpass" "$PREFIX/bin/unity-askpass"
install -m 755 "$ROOT/apps/unity-auth/unity-sudo" "$PREFIX/bin/unity-sudo"
install -m 755 "$ROOT/apps/unity-run/unity-run" "$PREFIX/bin/unity-run"
install -m 755 "$ROOT/apps/unity-lockscreen/unity-78-lockscreen" "$PREFIX/libexec/unity-78-lockscreen"
install -m 755 "$ROOT/apps/unity-lockscreen/unity-78-lock" "$PREFIX/bin/unity-78-lock"
install -d "$PREFIX/sbin" "$PREFIX/etc" /etc/pam.d /etc/systemd/system
install -m 755 "$ROOT/display-manager/unity-dm" "$PREFIX/sbin/unity-dm"
install -m 755 "$ROOT/display-manager/unity-78-greeter" "$PREFIX/libexec/unity-78-greeter"
install -m 755 "$ROOT/display-manager/unity-dm-ctl" "$PREFIX/bin/unity-dm-ctl"
if [ ! -f "$PREFIX/etc/unity-dm.conf" ]; then
  install -m 644 "$ROOT/display-manager/unity-dm.conf" "$PREFIX/etc/unity-dm.conf"
fi
install -m 644 "$ROOT/display-manager/pam.d/unity-dm" /etc/pam.d/unity-dm
install -m 644 "$ROOT/display-manager/unity-dm.service" /etc/systemd/system/unity-dm.service
for shim in gksudo gksu kdesudo kdesu; do
  ln -sf "$PREFIX/bin/unity-sudo" "$PREFIX/bin/$shim"
done
# OS-wide SUDO_ASKPASS / SSH_ASKPASS default for Unity 7.8 sessions
if [ -d /etc/profile.d ]; then
  cat > /etc/profile.d/unity-78-auth.sh <<'EOF'
# Unity 7.8 MUA default graphical askpass for sudo -A / ssh
if [ -x /opt/unity-7.8/bin/unity-askpass ]; then
  export SUDO_ASKPASS="${SUDO_ASKPASS:-/opt/unity-7.8/bin/unity-askpass}"
  export SSH_ASKPASS="${SSH_ASKPASS:-/opt/unity-7.8/bin/unity-askpass}"
fi
EOF
  chmod 644 /etc/profile.d/unity-78-auth.sh
fi
install -m 644 "$ROOT/session/unity-7.8.conf" "$PREFIX/etc/compizconfig/config"
install -m 644 "$ROOT/session/unity-7.8.ini" "$PREFIX/etc/compizconfig/unity-7.8.ini"
install -m 644 "$ROOT/session/autostart"/*.desktop "$PREFIX/etc/xdg/autostart/"

# Populate isolated Compiz plugin & metadata dirs inside PREFIX (multi-arch & multi-distro safe)
if [ ! -f "$PREFIX/share/compiz/unityshell.xml" ]; then
  intltool-merge -x -u --no-translations "$ROOT/unity/plugins/unityshell/unityshell.xml.in" "$PREFIX/share/compiz/unityshell.xml" 2>/dev/null \
    || sed -E 's|<_([a-zA-Z0-9_-]+)>|<\1>|g; s|</_([a-zA-Z0-9_-]+)>|</\1>|g' "$ROOT/unity/plugins/unityshell/unityshell.xml.in" > "$PREFIX/share/compiz/unityshell.xml"
fi
if [ ! -f "$PREFIX/share/compiz/unitymtgrabhandles.xml" ]; then
  intltool-merge -x -u --no-translations "$ROOT/unity/plugins/unity-mt-grab-handles/unitymtgrabhandles.xml.in" "$PREFIX/share/compiz/unitymtgrabhandles.xml" 2>/dev/null \
    || sed -E 's|<_([a-zA-Z0-9_-]+)>|<\1>|g; s|</_([a-zA-Z0-9_-]+)>|</\1>|g' "$ROOT/unity/plugins/unity-mt-grab-handles/unitymtgrabhandles.xml.in" > "$PREFIX/share/compiz/unitymtgrabhandles.xml"
fi
for cdir in /usr/lib/x86_64-linux-gnu/compiz /usr/lib/aarch64-linux-gnu/compiz /usr/lib64/compiz /usr/lib/compiz; do
  [ -d "$cdir" ] || continue
  for p in "$cdir"/*.so; do
    [ -e "$p" ] || continue
    base="$(basename "$p")"
    case "$base" in
      libunityshell.so|libunitymtgrabhandles.so) continue ;;
    esac
    ln -sf "$p" "$PREFIX/lib/compiz/$base"
  done
done
for m in /usr/share/compiz/*; do
  [ -e "$m" ] || continue
  base="$(basename "$m")"
  case "$base" in
    unityshell.xml|unitymtgrabhandles.xml|unitymtgrabhandles) continue ;;
  esac
  ln -sf "$m" "$PREFIX/share/compiz/$base"
done

# Register isolated CompizConfig profile where libcompizconfig reads it (/etc/compizconfig/)
install -d /etc/compizconfig
install -m 644 "$ROOT/session/unity-7.8.conf" /etc/compizconfig/unity-7.8.conf
install -m 644 "$ROOT/session/unity-7.8.ini" /etc/compizconfig/unity-7.8.ini
install -m 644 "$ROOT/session/unity-7.8.ini" /etc/compizconfig/unity-7.8-lowgfx.ini

# Compile GSettings schemas & refresh icon/desktop caches inside PREFIX
if [ -d "$PREFIX/share/glib-2.0/schemas" ]; then
  glib-compile-schemas "$PREFIX/share/glib-2.0/schemas" || true
fi
gtk-update-icon-cache -f -t "$PREFIX/share/icons/hicolor" 2>/dev/null || true
gtk-update-icon-cache -f -t "$PREFIX/share/icons/Unity-Mono-Flat" 2>/dev/null || true
update-desktop-database "$PREFIX/share/applications" 2>/dev/null || true

if id "$TARGET_USER" >/dev/null 2>&1; then
  chown -R "$TARGET_USER:$TARGET_USER" "$PREFIX"
fi

# Wayland DRM/KMS + GLAMOR Xwayland session entry
install -d /usr/share/wayland-sessions
if [ -x "$PREFIX/bin/unity-compositor" ] || [ -x "$ROOT/wayland-rs/target/release/unity-compositor" ]; then
  install -m 644 "$ROOT/wayland/unity-7.8-wayland.desktop" /usr/share/wayland-sessions/unity-7.8-wayland.desktop
  install -m 755 "$ROOT/wayland/unity-7.8-wayland-session" "$PREFIX/bin/unity-7.8-wayland-session"
  if [ -x "$ROOT/wayland-rs/target/release/unity-compositor" ]; then
    install -m 755 "$ROOT/wayland-rs/target/release/unity-compositor" "$PREFIX/bin/unity-compositor"
  fi
fi

# Standalone X11 fallback session entry (for bare-bones VMs/servers without DRM KMS)
if [ "$INSTALL_X11_SESSION" = "1" ]; then
  install -d /usr/share/xsessions
  cat > /usr/share/xsessions/unity-7.8-x11.desktop <<X11EOF
[Desktop Entry]
Name=Unity 7.8 (X11)
Comment=Standalone Unity 7.8 Desktop Environment over Xorg
Exec=${PREFIX}/bin/unity-7.8-session
TryExec=${PREFIX}/bin/unity-7.8-session
Type=Application
DesktopNames=Unity;Unity78;Unity7
X11EOF
fi

# Dedicated standalone unity-78-* systemd user units
install -d /usr/lib/systemd/user /usr/lib/systemd/user/unity-78-scope-home.service.d
install -m 644 "$ROOT/session/systemd"/unity-78-*.service /usr/lib/systemd/user/
install -m 644 "$ROOT/session/systemd"/unity-78-session.target /usr/lib/systemd/user/
install -m 644 "$ROOT/session/systemd/unity-78-scope-home.service.d/order.conf" \
  /usr/lib/systemd/user/unity-78-scope-home.service.d/order.conf

# Enable standalone unity-78-* units under unity-78-session.target and install D-Bus scope activation
if [ -n "$TARGET_HOME" ] && [ -d "$TARGET_HOME" ]; then
  WANTS="$TARGET_HOME/.config/systemd/user/unity-78-session.target.wants"
  DBUS_USER_DIR="$TARGET_HOME/.local/share/dbus-1/services"
  install -d -o "$TARGET_USER" -g "$TARGET_USER" "$WANTS" "$DBUS_USER_DIR"
  for unit in "$ROOT/session/systemd"/unity-78-*.service; do
    base="$(basename "$unit")"
    case "$base" in
      unity-78-indicator-bluetooth.service|unity-78-indicator-datetime.service|unity-78-indicator-keyboard.service|unity-78-indicator-network.service|unity-78-indicator-power.service|unity-78-indicator-printers.service|unity-78-indicator-session.service|unity-78-indicator-sound.service)
        rm -f "$WANTS/$base"
        continue
        ;;
    esac
    ln -sf "/usr/lib/systemd/user/$base" "$WANTS/$base"
  done
  if [ -d "$ROOT/scopes/dbus-services" ]; then
    install -m 644 -o "$TARGET_USER" -g "$TARGET_USER" \
      "$ROOT/scopes/dbus-services"/com.canonical.Unity.Scope.Unity78.*.service \
      "$DBUS_USER_DIR/"
  fi
  chown -h "$TARGET_USER:$TARGET_USER" "$WANTS"/* 2>/dev/null || true
fi

echo "Unity 7.8 standalone desktop installed cleanly to $PREFIX!"
