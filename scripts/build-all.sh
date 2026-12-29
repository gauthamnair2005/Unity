#!/usr/bin/env bash
# Unified Self-Contained Unity 7.8 Standalone Builder (Out-of-Tree + DESTDIR-safe)
# Compiles Unity 7.8 Shell (with Host OS Logo), HUD, Global Menu, AppIndicator Tray,
# Control Center Indicator, Scopes Host, Native MUA Suite (Settings, Files, Software,
# Notes, Archiver, Media Player, Clock, Terminal, Calculator, Desktop), Chameleon Theme,
# Unity-Mono-Flat Icons, Standalone Daemons, and Rust Wayland Compositor into PREFIX=/opt/unity-7.8.
#
# Zero dependency on gnome-session, gnome-shell, gnome-control-center, unity-settings-daemon,
# or legacy Unity 7.7 packages.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PREFIX="${PREFIX:-/opt/unity-7.8}"
DESTDIR="${DESTDIR:-}"
STAGE="${DESTDIR}${PREFIX}"
BUILD_DIR="${BUILD_DIR:-/tmp/unity-7.8-build}"
JOBS="${JOBS:-$(nproc)}"

RESUME="${RESUME:-0}"
BUILD_WAYLAND="${BUILD_WAYLAND:-1}"
BUILD_CLASSIC_UCC="${BUILD_CLASSIC_UCC:-0}"
BUILD_LEGACY_INDICATORS="${BUILD_LEGACY_INDICATORS:-0}"

CFLAGS_SAFE="-O2 -Wno-error -Wno-incompatible-pointer-types -Wno-implicit-function-declaration -Wno-int-conversion"
CXXFLAGS_SAFE="-O2 -Wno-error -std=c++14"

export PKG_CONFIG_PATH="$STAGE/lib/pkgconfig:$STAGE/share/pkgconfig:$PREFIX/lib/pkgconfig:${PKG_CONFIG_PATH:-}"
export PATH="$STAGE/bin:$PREFIX/bin:$PATH"

mkdir -p "$BUILD_DIR/lib" "$STAGE"/{bin,lib,libexec,lib/indicators3/7,lib/systemd/user,lib/mua/mua,lib/unity-software,share/unity/icons,share/unity/scopes,share/unity/indicators,share/applications,share/dbus-1/services,share/icons/hicolor/scalable/apps,etc/xdg/autostart}

# Fallback libcrypt.so symlink when only runtime libcrypt.so.1 is present
LDFLAGS_SAFE="${LDFLAGS:-}"
for crypt_cand in /usr/lib/x86_64-linux-gnu/libcrypt.so.1 /usr/lib/aarch64-linux-gnu/libcrypt.so.1 /usr/lib64/libcrypt.so.1 /usr/lib/libcrypt.so.1; do
  if ! ldconfig -p 2>/dev/null | grep -q 'libcrypt\.so ' && [ -e "$crypt_cand" ]; then
    ln -sf "$crypt_cand" "$BUILD_DIR/lib/libcrypt.so"
    LDFLAGS_SAFE="-L$BUILD_DIR/lib ${LDFLAGS_SAFE}"
    break
  fi
done

echo "=== [1/6] Building Unity 7.8 Shell (Compiz + Nux + Dash + Panel Service + Host OS Logo) ==="
if [ "$RESUME" = "1" ] && [ -f "$STAGE/lib/compiz/libunityshell.so" ] && [ -f "$STAGE/lib/unity/unity-panel-service" ]; then
  echo "--- Skipping Stage 1 (already staged in $STAGE) ---"
else
  COMPIZ_MOD_DIR="$(find /usr/share -maxdepth 4 -name 'FindCompiz.cmake' -exec dirname {} \; 2>/dev/null | head -n1 || true)"
  [ -n "$COMPIZ_MOD_DIR" ] || COMPIZ_MOD_DIR="/usr/share/cmake/Modules"
  cmake -S "$ROOT/unity" -B "$BUILD_DIR/unity" \
    -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
    -DCMAKE_MODULE_PATH="${COMPIZ_MOD_DIR};/usr/share/compiz/cmake" \
    -DCMAKE_INSTALL_PREFIX="$PREFIX" \
    -DCMAKE_INSTALL_LIBDIR=lib \
    -DCMAKE_BUILD_TYPE=Release \
    -DENABLE_UNIT_TESTS=OFF \
    -DUSE_PCH=OFF \
    -DCOMPIZ_PLUGIN_INSTALL_TYPE=package \
    -DCOMPIZ_DESTDIR="$PREFIX" \
    -DCOMPIZ_RUN_LDCONFIG=OFF \
    -DCOMPIZ_WERROR=OFF \
    -DGSETTINGS_LOCALINSTALL=ON
  make -C "$BUILD_DIR/unity" -j"$JOBS"
  make -C "$BUILD_DIR/unity" install DESTDIR="$DESTDIR"
fi

# Populate isolated Compiz plugin & metadata dirs with Unity 7.8's own unityshell/mtgrabhandles
# plus symlinks to base Compiz plugins (multi-arch & multi-distro safe, never host Unity 7.7!)
mkdir -p "$STAGE/lib/compiz" "$STAGE/share/compiz"
if [ ! -f "$STAGE/share/compiz/unityshell.xml" ]; then
  intltool-merge -x -u --no-translations "$ROOT/unity/plugins/unityshell/unityshell.xml.in" "$STAGE/share/compiz/unityshell.xml" 2>/dev/null \
    || sed -E 's|<_([a-zA-Z0-9_-]+)>|<\1>|g; s|</_([a-zA-Z0-9_-]+)>|</\1>|g' "$ROOT/unity/plugins/unityshell/unityshell.xml.in" > "$STAGE/share/compiz/unityshell.xml"
fi
if [ ! -f "$STAGE/share/compiz/unitymtgrabhandles.xml" ]; then
  intltool-merge -x -u --no-translations "$ROOT/unity/plugins/unity-mt-grab-handles/unitymtgrabhandles.xml.in" "$STAGE/share/compiz/unitymtgrabhandles.xml" 2>/dev/null \
    || sed -E 's|<_([a-zA-Z0-9_-]+)>|<\1>|g; s|</_([a-zA-Z0-9_-]+)>|</\1>|g' "$ROOT/unity/plugins/unity-mt-grab-handles/unitymtgrabhandles.xml.in" > "$STAGE/share/compiz/unitymtgrabhandles.xml"
fi
for cdir in /usr/lib/x86_64-linux-gnu/compiz /usr/lib/aarch64-linux-gnu/compiz /usr/lib64/compiz /usr/lib/compiz; do
  [ -d "$cdir" ] || continue
  for p in "$cdir"/*.so; do
    [ -e "$p" ] || continue
    base="$(basename "$p")"
    case "$base" in
      libunityshell.so|libunitymtgrabhandles.so) continue ;;
    esac
    ln -sf "$p" "$STAGE/lib/compiz/$base"
  done
done
for m in /usr/share/compiz/*; do
  [ -e "$m" ] || continue
  base="$(basename "$m")"
  case "$base" in
    unityshell.xml|unitymtgrabhandles.xml|unitymtgrabhandles) continue ;;
  esac
  ln -sf "$m" "$STAGE/share/compiz/$base"
done

if [ "$BUILD_CLASSIC_UCC" = "1" ] && [ -d "$ROOT/unity-control-center" ]; then
  echo "=== [Optional] Building Classic C Control Center (BUILD_CLASSIC_UCC=1) ==="
  mkdir -p "$BUILD_DIR/src/unity-control-center"
  rsync -a --delete "$ROOT/unity-control-center/" "$BUILD_DIR/src/unity-control-center/"
  (
    cd "$BUILD_DIR/src/unity-control-center"
    if [ ! -x ./configure ] || [ ./configure.ac -nt ./configure ]; then
      autoreconf -fi || NOCONFIGURE=1 ./autogen.sh
    fi
    CFLAGS="$CFLAGS_SAFE" CXXFLAGS="$CXXFLAGS_SAFE" LDFLAGS="$LDFLAGS_SAFE" \
      ./configure \
        --prefix="$PREFIX" \
        --libexecdir="$PREFIX/libexec" \
        --libdir="$PREFIX/lib" \
        --sysconfdir="$PREFIX/etc" \
        --disable-static \
        --disable-update-mimedb \
        --with-cheese=no \
        --enable-onlineaccounts
    make -j"$JOBS"
    make install DESTDIR="$DESTDIR"
  )
fi

echo "=== [2/6] Building Standalone Panel Core (HUD, Global Menu, AppIndicator Tray & Control Center) ==="
build_cmake_ind() {
  local name="$1"; shift
  echo "--- CMake component: $name ---"
  cmake -S "$ROOT/indicators/$name" -B "$BUILD_DIR/ind-$name" \
    -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
    -DCMAKE_INSTALL_PREFIX="$PREFIX" \
    -DCMAKE_INSTALL_LIBDIR=lib \
    -DCMAKE_INSTALL_LIBEXECDIR=libexec \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_C_FLAGS="$CFLAGS_SAFE" \
    -DCMAKE_CXX_FLAGS="$CXXFLAGS_SAFE" \
    -Denable_tests=OFF \
    -DENABLE_TESTS=OFF \
    "$@"
  make -C "$BUILD_DIR/ind-$name" -j"$JOBS"
  make -C "$BUILD_DIR/ind-$name" install DESTDIR="$DESTDIR"
}

build_autotools_ind() {
  local name="$1"; shift
  echo "--- Autotools component: $name ---"
  mkdir -p "$BUILD_DIR/src/$name"
  rsync -a --delete "$ROOT/indicators/$name/" "$BUILD_DIR/src/$name/"
  (
    cd "$BUILD_DIR/src/$name"
    if [ ! -x ./configure ]; then
      NOCONFIGURE=1 ./autogen.sh || autoreconf -fi
    fi
    CFLAGS="$CFLAGS_SAFE" CXXFLAGS="$CXXFLAGS_SAFE" \
      ./configure \
        --prefix="$PREFIX" \
        --libexecdir="$PREFIX/libexec" \
        --libdir="$PREFIX/lib" \
        --disable-static \
        --disable-tests \
        "$@"
    make -j"$JOBS"
    make install DESTDIR="$DESTDIR" \
      INDICATORDIR="$PREFIX/lib/indicators3/7" \
      SYSTEMD_USERDIR="$PREFIX/lib/systemd/user"
  )
}

build_cmake_ind hud -DENABLE_DOCUMENTATION=OFF -DLOCAL_INSTALL=ON
build_autotools_ind indicator-appmenu --with-gtk=3
build_autotools_ind indicator-application --with-gtk=3

if [ "$BUILD_LEGACY_INDICATORS" = "1" ]; then
  build_cmake_ind indicator-datetime
  build_cmake_ind indicator-power
  build_cmake_ind indicator-session
  build_cmake_ind indicator-sound
  build_autotools_ind indicator-notifications
  build_autotools_ind indicator-printers
  build_autotools_ind indicator-bluetooth
  build_autotools_ind indicator-keyboard --with-indicator-dir="$PREFIX/share/unity/indicators"
fi

# Native Unity 7.8 Control Center panel indicator & BlueZ Pairing Agent/Wizard
gcc -O2 -shared -fPIC -Wall -Wno-deprecated-declarations \
  "$ROOT/indicators/control-center-indicator/libcontrolcenter.c" \
  $(pkg-config --cflags --libs indicator3-0.4 gtk+-3.0 gio-2.0) \
  -o "$STAGE/lib/indicators3/7/libcontrolcenter.so"

install -m 755 "$ROOT/indicators/indicator-bluetooth/unity-78-bluetooth-agent" \
  "$STAGE/libexec/unity-78-bluetooth-agent"
cat > "$STAGE/bin/unity-bluetooth-wizard" <<BTWRAP
#!/usr/bin/env bash
exec /usr/bin/python3 ${PREFIX}/libexec/unity-78-bluetooth-agent --wizard "\$@"
BTWRAP
chmod 755 "$STAGE/bin/unity-bluetooth-wizard"
ln -sf "$PREFIX/bin/unity-bluetooth-wizard" "$STAGE/bin/bluetooth-wizard"

if [ -d "$STAGE/share/glib-2.0/schemas" ]; then
  glib-compile-schemas "$STAGE/share/glib-2.0/schemas" || true
fi

echo "=== [3/6] Building Unity 7.8 Scopes Host, Home Order Shim & Daemons ==="
valac --pkg unity --pkg gio-2.0 --pkg gio-unix-2.0 --pkg json-glib-1.0 --pkg posix \
  -o "$STAGE/libexec/unity-78-scope-host" \
  "$ROOT/scopes/unity-78-scope-host.vala"

gcc -shared -fPIC -O2 -Wall $(pkg-config --cflags --libs gio-2.0) -ldl -lpthread \
  -o "$STAGE/lib/libunity-78-home-order.so" \
  "$ROOT/scopes/unity-78-home-order.c"

install -m 755 "$ROOT/scopes/unity-78-scope-daemon" "$STAGE/libexec/unity-78-scope-daemon"
install -m 755 "$ROOT/scopes/unity-78-scope-backend.py" "$STAGE/libexec/unity-78-scope-backend.py"
install -m 755 "$ROOT/scopes/unity-78-music-player" "$STAGE/libexec/unity-78-music-player"
install -m 755 "$ROOT/scopes/unity-78-dash-cleaner" "$STAGE/libexec/unity-78-dash-cleaner"
install -m 755 "$ROOT/scopes/unity-78-bghash-sync" "$STAGE/libexec/unity-78-bghash-sync"
install -m 755 "$ROOT/scopes/unity-78-dash-clean" "$STAGE/bin/unity-78-dash-clean"

echo "=== [4/6] Installing Scope Definitions, D-Bus Activation & Provider Icons ==="
rsync -a "$ROOT/scopes/scope-definitions/" "$STAGE/share/unity/scopes/"
install -m 644 "$ROOT/scopes/dbus-services"/com.canonical.Unity.Scope.Unity78.*.service "$STAGE/share/dbus-1/services/"
install -m 644 "$ROOT/scopes/icons"/provider-*.svg "$STAGE/share/unity/icons/"
install -m 644 "$ROOT/apps/icons"/*.svg "$STAGE/share/icons/hicolor/scalable/apps/"
install -m 644 "$ROOT/scopes/applications/unity-dash-music.desktop" "$STAGE/share/applications/unity-dash-music.desktop"

echo "=== [5/6] Building & Installing Native Unity 7.8.1 MUA Suite, Theme, Icons & Standalone Daemons ==="
install -m 644 "$ROOT/apps/mua/mua"/*.py "$STAGE/lib/mua/mua/"
install -d "$STAGE/share/mua"
install -m 644 "$ROOT/themes/mua/mua.css" "$STAGE/share/mua/mua.css"

# Unity-Chameleon GTK3 theme & Unity-Mono-Flat monochrome Dash-style icon theme
install -d "$STAGE/share/themes/Unity-Chameleon/gtk-3.0"
install -m 644 "$ROOT/themes/gtk/Unity-Chameleon/index.theme" "$STAGE/share/themes/Unity-Chameleon/index.theme"
install -m 644 "$ROOT/themes/gtk/Unity-Chameleon/gtk-3.0/gtk.css" "$STAGE/share/themes/Unity-Chameleon/gtk-3.0/gtk.css"
python3 "$ROOT/scripts/generate-mono-flat-icons.py" "$STAGE/share/icons/Unity-Mono-Flat"
if [ -d "$ROOT/themes/icons/Unity-Mono-Flat" ]; then
  rsync -a "$ROOT/themes/icons/Unity-Mono-Flat/" "$STAGE/share/icons/Unity-Mono-Flat/"
fi
gtk-update-icon-cache -f -t "$STAGE/share/icons/Unity-Mono-Flat" 2>/dev/null || true

# Preserve optional compiled C control center if built, install native MUA Settings as primary
if [ -f "$STAGE/bin/unity-control-center" ] && file "$STAGE/bin/unity-control-center" | grep -q ELF; then
  mv "$STAGE/bin/unity-control-center" "$STAGE/libexec/unity-control-center-classic"
fi
install -m 755 "$ROOT/apps/unity-settings/unity-control-center" "$STAGE/bin/unity-control-center"
install -m 644 "$ROOT/apps/unity-settings/oauth_helper.py" "$STAGE/bin/oauth_helper.py"
install -m 755 "$ROOT/apps/unity-files/unity-files" "$STAGE/bin/unity-files"
install -m 755 "$ROOT/apps/unity-files/unity-file-dialog" "$STAGE/bin/unity-file-dialog"
install -m 755 "$ROOT/apps/unity-software/unity-software" "$STAGE/bin/unity-software"
install -m 644 "$ROOT/apps/unity-software/backends.py" "$STAGE/lib/unity-software/backends.py"
install -m 755 "$ROOT/apps/unity-notes/unity-notes" "$STAGE/bin/unity-notes"
install -m 755 "$ROOT/apps/unity-archiver/unity-archiver" "$STAGE/bin/unity-archiver"
install -m 755 "$ROOT/apps/unity-media-player/unity-media-player" "$STAGE/bin/unity-media-player"
install -m 755 "$ROOT/apps/unity-music/unity-music" "$STAGE/bin/unity-music"
install -m 755 "$ROOT/apps/unity-tweak-tool/unity-tweak-tool" "$STAGE/bin/unity-tweak-tool"
install -m 755 "$ROOT/apps/unity-clock/unity-clock" "$STAGE/bin/unity-clock"
install -m 755 "$ROOT/apps/unity-task-manager/unity-task-manager" "$STAGE/bin/unity-task-manager"
install -m 755 "$ROOT/apps/unity-disks/unity-disks" "$STAGE/bin/unity-disks"
install -m 755 "$ROOT/apps/unity-document-viewer/unity-document-viewer" "$STAGE/bin/unity-document-viewer"
install -m 755 "$ROOT/apps/unity-photos/unity-photos" "$STAGE/bin/unity-photos"
install -m 755 "$ROOT/apps/unity-connectivity/unity-connectivity" "$STAGE/bin/unity-connectivity"
install -m 755 "$ROOT/apps/unity-sound-recorder/unity-sound-recorder" "$STAGE/bin/unity-sound-recorder"
install -m 755 "$ROOT/apps/unity-camera/unity-camera" "$STAGE/bin/unity-camera"
install -m 755 "$ROOT/apps/unity-mua-studio/unity-mua-studio" "$STAGE/bin/unity-mua-studio"
install -m 755 "$ROOT/apps/unity-calendar/unity-calendar" "$STAGE/bin/unity-calendar"
install -m 755 "$ROOT/apps/unity-mail/unity-mail" "$STAGE/bin/unity-mail"
install -m 755 "$ROOT/apps/unity-maps/unity-maps" "$STAGE/bin/unity-maps"
install -m 755 "$ROOT/apps/unity-weather/unity-weather" "$STAGE/bin/unity-weather"
install -m 755 "$ROOT/apps/unity-contacts/unity-contacts" "$STAGE/bin/unity-contacts"
install -m 755 "$ROOT/apps/unity-screenshot/unity-screenshot" "$STAGE/bin/unity-screenshot"
install -m 755 "$ROOT/apps/unity-logs/unity-logs" "$STAGE/bin/unity-logs"
install -m 755 "$ROOT/apps/unity-passwords/unity-passwords" "$STAGE/bin/unity-passwords"
install -m 755 "$ROOT/apps/unity-calculator/unity-calculator" "$STAGE/bin/unity-calculator"
install -m 755 "$ROOT/apps/unity-terminal/unity-terminal" "$STAGE/bin/unity-terminal"
ln -sf "$PREFIX/bin/unity-terminal" "$STAGE/bin/gnome-terminal"
install -d "$STAGE/lib/unity-auth"
install -m 644 "$ROOT/apps/unity-auth/auth_dialog.py" "$STAGE/lib/unity-auth/auth_dialog.py"
install -m 755 "$ROOT/apps/unity-auth/unity-polkit-agent" "$STAGE/libexec/unity-polkit-agent"
install -m 755 "$ROOT/apps/unity-auth/unity-askpass" "$STAGE/bin/unity-askpass"
install -m 755 "$ROOT/apps/unity-auth/unity-sudo" "$STAGE/bin/unity-sudo"
install -m 755 "$ROOT/apps/unity-run/unity-run" "$STAGE/bin/unity-run"
for shim in gksudo gksu kdesudo kdesu; do
  ln -sf "$PREFIX/bin/unity-sudo" "$STAGE/bin/$shim"
done
ln -sf "$PREFIX/bin/unity-terminal" "$STAGE/bin/x-terminal-emulator"

valac -X -w --pkg gtk+-3.0 --pkg gio-2.0 --pkg gio-unix-2.0 --pkg gdk-3.0 --pkg cairo --pkg gtk-layer-shell-0 \
  -o "$STAGE/libexec/unity-desktop" \
  "$ROOT/apps/unity-files/unity-desktop.vala"

# Standalone Session, Settings, Wellbeing, Gestures, Clipboard, Media Keys & Panel Shell
install -m 755 "$ROOT/apps/unity-gestures/unity-78-gestures" "$STAGE/libexec/unity-78-gestures"
install -m 755 "$ROOT/session/unity-78-session-manager" "$STAGE/libexec/unity-78-session-manager"
install -m 755 "$ROOT/session/unity-78-settings-daemon" "$STAGE/libexec/unity-78-settings-daemon"
install -m 755 "$ROOT/session/unity-78-media-keys" "$STAGE/libexec/unity-78-media-keys"
install -m 755 "$ROOT/session/unity-78-wellbeing" "$STAGE/libexec/unity-78-wellbeing"
if [ -d "$ROOT/rust/mua-rs" ]; then
  install -d "$STAGE/share/mua-rs"
  rsync -a --exclude target "$ROOT/rust/mua-rs/" "$STAGE/share/mua-rs/"
  if command -v cargo >/dev/null 2>&1; then
    echo "=== Building Rustified Native MUA Apps & Union Pure-Wayland Display Manager ==="
    (
      cd "$ROOT/rust/mua-rs"
      CARGO_TARGET_DIR="$BUILD_DIR/mua-rs-target" cargo build --release --bins
      for bin in unity-run unity-logs unity-clock union-ctl; do
        if [ -x "$BUILD_DIR/mua-rs-target/release/$bin" ]; then
          install -m 755 "$BUILD_DIR/mua-rs-target/release/$bin" "$STAGE/bin/$bin"
        fi
      done
      if [ -x "$BUILD_DIR/mua-rs-target/release/union-dm" ]; then
        install -d "$STAGE/sbin"
        install -m 755 "$BUILD_DIR/mua-rs-target/release/union-dm" "$STAGE/sbin/union-dm"
      fi
      if [ -x "$BUILD_DIR/mua-rs-target/release/union-greeter" ]; then
        install -m 755 "$BUILD_DIR/mua-rs-target/release/union-greeter" "$STAGE/libexec/union-greeter"
      fi
    )
    install -d "$STAGE/etc" "$STAGE/share/union"
    install -m 644 "$ROOT/rust/mua-rs/union/etc/union.conf" "$STAGE/etc/union.conf"
    install -m 644 "$ROOT/rust/mua-rs/union/etc/union.service" "$STAGE/share/union/union.service"
    install -m 644 "$ROOT/rust/mua-rs/union/etc/pam-union" "$STAGE/share/union/pam-union"
    install -m 755 "$ROOT/scripts/enable-union.sh" "$STAGE/share/union/enable-union.sh"
  fi
fi
if [ -d "$ROOT/docs" ]; then
  install -d "$STAGE/share/doc/unity-7.8"
  install -m 644 "$ROOT/docs"/*.md "$STAGE/share/doc/unity-7.8/" 2>/dev/null || true
fi
install -m 755 "$ROOT/apps/unity-clipboard-emoji/unity-clipboard-emoji" "$STAGE/libexec/unity-78-clipboard-emoji"
install -m 755 "$ROOT/apps/unity-panel-shell/unity-78-panel-shell" "$STAGE/libexec/unity-78-panel-shell"
install -m 755 "$ROOT/apps/unity-osk/unity-78-osk" "$STAGE/libexec/unity-78-osk"
install -m 755 "$ROOT/apps/unity-media-monitor/unity-78-media-monitor" "$STAGE/libexec/unity-78-media-monitor"
install -m 755 "$ROOT/apps/unity-lockscreen/unity-78-lockscreen" "$STAGE/libexec/unity-78-lockscreen"
install -m 755 "$ROOT/apps/unity-lockscreen/unity-78-lock" "$STAGE/bin/unity-78-lock"

# Standalone Unity 7.8 Display Manager (`unity-dm`) & MUA Greeter (`unity-78-greeter`)
install -d "$STAGE/sbin" "$STAGE/etc" "$STAGE/share/unity-dm"
install -m 755 "$ROOT/display-manager/unity-dm" "$STAGE/sbin/unity-dm"
install -m 755 "$ROOT/display-manager/unity-78-greeter" "$STAGE/libexec/unity-78-greeter"
install -m 755 "$ROOT/display-manager/unity-dm-ctl" "$STAGE/bin/unity-dm-ctl"
install -m 644 "$ROOT/display-manager/unity-dm.conf" "$STAGE/etc/unity-dm.conf"
install -m 644 "$ROOT/display-manager/unity-dm.service" "$STAGE/share/unity-dm/unity-dm.service"
install -m 644 "$ROOT/display-manager/pam.d/unity-dm" "$STAGE/share/unity-dm/pam-unity-dm"

install -m 644 "$ROOT/apps/applications"/unity-*.desktop "$STAGE/share/applications/"
install -m 644 "$ROOT/apps/unity-notes/unity-notes.desktop" "$STAGE/share/applications/"
install -m 644 "$ROOT/apps/unity-archiver/unity-archiver.desktop" "$STAGE/share/applications/"
install -m 644 "$ROOT/apps/unity-media-player/unity-media-player.desktop" "$STAGE/share/applications/"
install -m 644 "$ROOT/apps/unity-terminal/unity-terminal.desktop" "$STAGE/share/applications/"
install -m 644 "$ROOT/apps/mua/mua-demo.desktop" "$STAGE/share/applications/"
install -m 644 "$ROOT/session/autostart"/*.desktop "$STAGE/etc/xdg/autostart/"

if [ "$BUILD_WAYLAND" = "1" ] && command -v cargo >/dev/null 2>&1; then
  echo "=== [6/6] Building Unite — Native Pure-Wayland Rust Compositor (Smithay 0.7) ==="
  (
    cd "$ROOT/wayland-rs"
    CARGO_TARGET_DIR="$BUILD_DIR/wayland-rs-target" cargo build --release
    install -m 755 "$BUILD_DIR/wayland-rs-target/release/unite" "$STAGE/bin/unite"
    ln -sf "$PREFIX/bin/unite" "$STAGE/bin/unity-compositor"
  )
  install -d "$STAGE/share/wayland-sessions"
  install -m 755 "$ROOT/wayland/unite-session" "$STAGE/bin/unite-session"
  install -m 755 "$ROOT/wayland/unity-7.8-wayland-session" "$STAGE/bin/unity-7.8-wayland-session"
  install -m 644 "$ROOT/wayland/unity-7.8-unite.desktop" "$STAGE/share/wayland-sessions/unity-7.8-unite.desktop"
  install -m 644 "$ROOT/wayland/unity-7.8-wayland.desktop" "$STAGE/share/wayland-sessions/unity-7.8-wayland.desktop"
else
  echo "=== [6/6] Skipping Unite Rust Wayland Compositor (BUILD_WAYLAND=$BUILD_WAYLAND) ==="
fi

echo "ALL_UNITY_781_STANDALONE_BUILT_OK -> $STAGE"
