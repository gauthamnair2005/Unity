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

install -d "$PREFIX/bin" "$PREFIX/libexec" "$PREFIX/etc/compizconfig" "$PREFIX/etc/xdg/autostart" "$PREFIX/lib/compiz" "$PREFIX/share/compiz"
install -m 755 "$ROOT/session/unity-7.8-session" "$PREFIX/bin/unity-7.8-session"
install -m 755 "$ROOT/session/unity-7.8-compiz-launcher" "$PREFIX/libexec/unity-7.8-compiz-launcher"
install -m 644 "$ROOT/session/unity-7.8.conf" "$PREFIX/etc/compizconfig/config"
install -m 644 "$ROOT/session/unity-7.8.ini" "$PREFIX/etc/compizconfig/unity-7.8.ini"
install -m 644 "$ROOT/session/autostart/nemo-unity-autostart.desktop" "$PREFIX/etc/xdg/autostart/nemo-unity-autostart.desktop"

# Populate isolated Compiz plugin & metadata dirs inside /opt/unity-7.8
# (keeps Unity 7.8's own libunityshell.so, libunitymtgrabhandles.so, and their XMLs!)
if [ ! -f "$PREFIX/share/compiz/unityshell.xml" ]; then
  intltool-merge -x -u --no-translations "$ROOT/unity/plugins/unityshell/unityshell.xml.in" "$PREFIX/share/compiz/unityshell.xml" 2>/dev/null \
    || sed -E 's|<_([a-zA-Z0-9_-]+)>|<\1>|g; s|</_([a-zA-Z0-9_-]+)>|</\1>|g' "$ROOT/unity/plugins/unityshell/unityshell.xml.in" > "$PREFIX/share/compiz/unityshell.xml"
fi
if [ ! -f "$PREFIX/share/compiz/unitymtgrabhandles.xml" ]; then
  intltool-merge -x -u --no-translations "$ROOT/unity/plugins/unity-mt-grab-handles/unitymtgrabhandles.xml.in" "$PREFIX/share/compiz/unitymtgrabhandles.xml" 2>/dev/null \
    || sed -E 's|<_([a-zA-Z0-9_-]+)>|<\1>|g; s|</_([a-zA-Z0-9_-]+)>|</\1>|g' "$ROOT/unity/plugins/unity-mt-grab-handles/unitymtgrabhandles.xml.in" > "$PREFIX/share/compiz/unitymtgrabhandles.xml"
fi
for p in /usr/lib/x86_64-linux-gnu/compiz/*.so; do
  [ -e "$p" ] || continue
  base="$(basename "$p")"
  case "$base" in
    libunityshell.so|libunitymtgrabhandles.so) continue ;;
  esac
  ln -sf "$p" "$PREFIX/lib/compiz/$base"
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
# Never touches host unity.conf/unity.ini or Bleeding Edge unity-legacy.conf/unity-legacy.ini!
install -d /etc/compizconfig
install -m 644 "$ROOT/session/unity-7.8.conf" /etc/compizconfig/unity-7.8.conf
install -m 644 "$ROOT/session/unity-7.8.ini" /etc/compizconfig/unity-7.8.ini
install -m 644 "$ROOT/session/unity-7.8.ini" /etc/compizconfig/unity-7.8-lowgfx.ini

# Compile GSettings schemas & refresh icon cache inside /opt/unity-7.8
if [ -d "$PREFIX/share/glib-2.0/schemas" ]; then
  glib-compile-schemas "$PREFIX/share/glib-2.0/schemas" || true
fi
gtk-update-icon-cache -f -t "$PREFIX/share/icons/hicolor" 2>/dev/null || true

if id "$TARGET_USER" >/dev/null 2>&1; then
  chown -R "$TARGET_USER:$TARGET_USER" "$PREFIX"
fi

# LightDM X11 + Native Wayland session entries (distinct from Host 'unity.desktop' and Bleeding Edge 'unity-legacy.desktop')
install -d /usr/share/xsessions /usr/share/wayland-sessions
install -m 644 "$ROOT/session/unity-7.8.desktop" /usr/share/xsessions/unity-7.8.desktop
install -m 644 "$ROOT/wayland/unity-7.8.1-wayland.desktop" /usr/share/wayland-sessions/unity-7.8.1-wayland.desktop
install -m 755 "$ROOT/wayland/unity-7.8-wayland-session" "$PREFIX/bin/unity-7.8-wayland-session"
install -m 755 "$ROOT/wayland/unity-wl-shell" "$PREFIX/libexec/unity-wl-shell"
install -m 755 "$ROOT/wayland/unity-78-wl-apply-config" "$PREFIX/libexec/unity-78-wl-apply-config"
install -m 755 "$ROOT/apps/unity-gestures/unity-78-gestures" "$PREFIX/libexec/unity-78-gestures"
install -d "$PREFIX/share/themes/Unity-7.8-Ambiance/openbox-3"
install -m 644 "$ROOT/wayland/theme/openbox-3/themerc" "$PREFIX/share/themes/Unity-7.8-Ambiance/openbox-3/themerc"
# Bundle real Ambiance Metacity PNG titlebar buttons for pixel-exact Unity 7.5 Wayland window borders
if [ -d /usr/share/themes/Ambiance/metacity-1 ]; then
  AMB=/usr/share/themes/Ambiance/metacity-1
  TDIR="$PREFIX/share/themes/Unity-7.8-Ambiance/openbox-3"
  install -m 644 "$AMB/close_focused_normal.png" "$TDIR/close-active.png"
  install -m 644 "$AMB/close_focused_prelight.png" "$TDIR/close_hover-active.png"
  install -m 644 "$AMB/close_unfocused.png" "$TDIR/close-inactive.png"
  install -m 644 "$AMB/close_unfocused_prelight.png" "$TDIR/close_hover-inactive.png"
  install -m 644 "$AMB/minimize_focused_normal.png" "$TDIR/iconify-active.png"
  install -m 644 "$AMB/minimize_focused_prelight.png" "$TDIR/iconify_hover-active.png"
  install -m 644 "$AMB/minimize_unfocused.png" "$TDIR/iconify-inactive.png"
  install -m 644 "$AMB/maximize_focused_normal.png" "$TDIR/max-active.png"
  install -m 644 "$AMB/maximize_focused_prelight.png" "$TDIR/max_hover-active.png"
  install -m 644 "$AMB/maximize_unfocused.png" "$TDIR/max-inactive.png"
  install -m 644 "$AMB/unmaximize_focused_normal.png" "$TDIR/max_toggled-active.png"
  install -m 644 "$AMB/unmaximize_focused_prelight.png" "$TDIR/max_toggled_hover-active.png"
  install -m 644 "$AMB/unmaximize_unfocused.png" "$TDIR/max_toggled-inactive.png"
fi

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
