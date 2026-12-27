#!/usr/bin/env bash
# Unified Self-Contained Unity 7.8 Builder (Out-of-Tree + DESTDIR-safe)
# Compiles Unity 7.8 shell (with Host OS Logo), own Control Center, all Indicators & HUD,
# Scopes, Home Order Shim, and daemons for PREFIX=/opt/unity-7.8 without dirtying git sources.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PREFIX="${PREFIX:-/opt/unity-7.8}"
DESTDIR="${DESTDIR:-}"
STAGE="${DESTDIR}${PREFIX}"
BUILD_DIR="${BUILD_DIR:-/tmp/unity-7.8-build}"
JOBS="${JOBS:-$(nproc)}"

RESUME="${RESUME:-0}"
CFLAGS_SAFE="-O2 -Wno-error -Wno-incompatible-pointer-types -Wno-implicit-function-declaration -Wno-int-conversion"
CXXFLAGS_SAFE="-O2 -Wno-error -std=c++14"

export PKG_CONFIG_PATH="$STAGE/lib/pkgconfig:$STAGE/share/pkgconfig:$PREFIX/lib/pkgconfig:${PKG_CONFIG_PATH:-}"
export PATH="$STAGE/bin:$PREFIX/bin:$PATH"

mkdir -p "$BUILD_DIR/lib" "$STAGE"/{bin,lib,libexec,lib/indicators3/7,lib/systemd/user,share/unity/icons,share/unity/scopes,share/unity/indicators,share/applications}

# Fallback libcrypt.so symlink when only runtime libcrypt.so.1 is present
LDFLAGS_SAFE="${LDFLAGS:-}"
if ! ldconfig -p 2>/dev/null | grep -q 'libcrypt\.so ' && [ -e /usr/lib/x86_64-linux-gnu/libcrypt.so.1 ]; then
  ln -sf /usr/lib/x86_64-linux-gnu/libcrypt.so.1 "$BUILD_DIR/lib/libcrypt.so"
  LDFLAGS_SAFE="-L$BUILD_DIR/lib ${LDFLAGS_SAFE}"
fi

echo "=== [1/5] Building Unity 7.8 Shell (Compiz + Nux + Dash + HUD + Host OS Logo) ==="
if [ "$RESUME" = "1" ] && [ -f "$STAGE/lib/compiz/libunityshell.so" ] && [ -f "$STAGE/lib/unity/unity-panel-service" ]; then
  echo "--- Skipping Stage 1 (already staged in $STAGE) ---"
else
  COMPIZ_MOD_DIR="$(dirname "$(dpkg -L compiz-dev 2>/dev/null | grep 'Modules/FindCompiz\.cmake$' | head -n1)" 2>/dev/null || true)"
  [ -n "$COMPIZ_MOD_DIR" ] && [ "$COMPIZ_MOD_DIR" != "." ] || COMPIZ_MOD_DIR="/usr/share/cmake-4.2/Modules"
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

# Ensure isolated Compiz plugin & metadata dirs have Unity 7.8's own unityshell/mtgrabhandles
# plus symlinks to base Compiz plugins/XMLs (never using host libunityshell.so!)
mkdir -p "$STAGE/lib/compiz" "$STAGE/share/compiz"
if [ ! -f "$STAGE/share/compiz/unityshell.xml" ]; then
  intltool-merge -x -u --no-translations "$ROOT/unity/plugins/unityshell/unityshell.xml.in" "$STAGE/share/compiz/unityshell.xml" 2>/dev/null \
    || sed -E 's|<_([a-zA-Z0-9_-]+)>|<\1>|g; s|</_([a-zA-Z0-9_-]+)>|</\1>|g' "$ROOT/unity/plugins/unityshell/unityshell.xml.in" > "$STAGE/share/compiz/unityshell.xml"
fi
if [ ! -f "$STAGE/share/compiz/unitymtgrabhandles.xml" ]; then
  intltool-merge -x -u --no-translations "$ROOT/unity/plugins/unity-mt-grab-handles/unitymtgrabhandles.xml.in" "$STAGE/share/compiz/unitymtgrabhandles.xml" 2>/dev/null \
    || sed -E 's|<_([a-zA-Z0-9_-]+)>|<\1>|g; s|</_([a-zA-Z0-9_-]+)>|</\1>|g' "$ROOT/unity/plugins/unity-mt-grab-handles/unitymtgrabhandles.xml.in" > "$STAGE/share/compiz/unitymtgrabhandles.xml"
fi
for p in /usr/lib/x86_64-linux-gnu/compiz/*.so; do
  [ -e "$p" ] || continue
  base="$(basename "$p")"
  case "$base" in
    libunityshell.so|libunitymtgrabhandles.so) continue ;;
  esac
  ln -sf "$p" "$STAGE/lib/compiz/$base"
done
for m in /usr/share/compiz/*; do
  [ -e "$m" ] || continue
  base="$(basename "$m")"
  case "$base" in
    unityshell.xml|unitymtgrabhandles.xml|unitymtgrabhandles) continue ;;
  esac
  ln -sf "$m" "$STAGE/share/compiz/$base"
done

echo "=== [2/5] Building Own Unity 7.8 Control Center (out-of-tree copy) ==="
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

# Rewrite Unity 7.8 Control Center desktop entries to explicitly run Unity 7.8's own Control Center
for df in "$STAGE/share/applications"/unity-*.desktop; do
  [ -f "$df" ] || continue
  sed -i -E "s|^Exec=unity-control-center|Exec=$PREFIX/bin/unity-control-center|g" "$df"
done

echo "=== [3/5] Building Own Panel Indicators & HUD ==="
build_cmake_ind() {
  local name="$1"; shift
  echo "--- CMake indicator: $name ---"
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

build_cmake_ind indicator-datetime
build_cmake_ind indicator-power
build_cmake_ind indicator-session
build_cmake_ind indicator-sound
build_cmake_ind hud -DENABLE_DOCUMENTATION=OFF -DLOCAL_INSTALL=ON

build_autotools_ind() {
  local name="$1"; shift
  echo "--- Autotools indicator: $name ---"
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

build_autotools_ind indicator-appmenu --with-gtk=3
build_autotools_ind indicator-application --with-gtk=3
build_autotools_ind indicator-notifications
build_autotools_ind indicator-printers
build_autotools_ind indicator-bluetooth
build_autotools_ind indicator-keyboard --with-indicator-dir="$PREFIX/share/unity/indicators"

# Native AppIndicator3 + libnm Network Indicator & BlueZ 5.87 Pairing Agent/Wizard
install -d "$STAGE/libexec/indicator-network" "$STAGE/share/dbus-1/services"
install -m 755 "$ROOT/indicators/indicator-network/indicator-network-service" \
  "$STAGE/libexec/indicator-network/indicator-network-service"
install -m 755 "$ROOT/indicators/indicator-bluetooth/unity-78-bluetooth-agent" \
  "$STAGE/libexec/unity-78-bluetooth-agent"
cat > "$STAGE/bin/unity-bluetooth-wizard" <<'BTWRAP'
#!/usr/bin/env bash
exec /usr/bin/python3 /opt/unity-7.8/libexec/unity-78-bluetooth-agent --wizard "$@"
BTWRAP
chmod 755 "$STAGE/bin/unity-bluetooth-wizard"
ln -sf "$PREFIX/bin/unity-bluetooth-wizard" "$STAGE/bin/bluetooth-wizard"

# Compile GSettings schemas in STAGE
if [ -d "$STAGE/share/glib-2.0/schemas" ]; then
  glib-compile-schemas "$STAGE/share/glib-2.0/schemas" || true
fi

echo "=== [4/5] Building Unity 7.8 Scopes Host, Home Order Shim & Daemons ==="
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

echo "=== [5/6] Installing Scope Definitions, D-Bus Activation, Provider Icons & Desktop Files ==="
rsync -a "$ROOT/scopes/scope-definitions/" "$STAGE/share/unity/scopes/"
install -d "$STAGE/share/dbus-1/services"
install -m 644 "$ROOT/scopes/dbus-services"/com.canonical.Unity.Scope.Unity78.*.service "$STAGE/share/dbus-1/services/"
install -m 644 "$ROOT/scopes/icons"/provider-*.svg "$STAGE/share/unity/icons/"
install -d "$STAGE/share/icons/hicolor/scalable/apps"
install -m 644 "$ROOT/apps/icons"/*.svg "$STAGE/share/icons/hicolor/scalable/apps/"
install -m 644 "$ROOT/scopes/applications/unity-dash-music.desktop" "$STAGE/share/applications/unity-dash-music.desktop"

echo "=== [6/7] Building & Installing Native Unity 7.8.1 MUA Apps, Chameleon Theme & Mono-Flat Icons ==="
install -d "$STAGE/lib/mua/mua"
install -m 644 "$ROOT/apps/mua/mua"/*.py "$STAGE/lib/mua/mua/"

# Install Unity-Chameleon GTK3 theme & Unity-Mono-Flat monochrome Dash-style icon theme
install -d "$STAGE/share/themes/Unity-Chameleon/gtk-3.0"
install -m 644 "$ROOT/themes/gtk/Unity-Chameleon/index.theme" "$STAGE/share/themes/Unity-Chameleon/index.theme"
install -m 644 "$ROOT/themes/gtk/Unity-Chameleon/gtk-3.0/gtk.css" "$STAGE/share/themes/Unity-Chameleon/gtk-3.0/gtk.css"
python3 "$ROOT/scripts/generate-mono-flat-icons.py" "$STAGE/share/icons/Unity-Mono-Flat"

# Preserve compiled C classic control center as optional fallback, install MUA Settings as primary
if [ -f "$STAGE/bin/unity-control-center" ] && file "$STAGE/bin/unity-control-center" | grep -q ELF; then
  mv "$STAGE/bin/unity-control-center" "$STAGE/libexec/unity-control-center-classic"
fi
install -m 755 "$ROOT/apps/unity-settings/unity-control-center" "$STAGE/bin/unity-control-center"
install -m 755 "$ROOT/apps/unity-files/unity-files" "$STAGE/bin/unity-files"
install -m 755 "$ROOT/apps/unity-files/unity-file-dialog" "$STAGE/bin/unity-file-dialog"
install -m 755 "$ROOT/apps/unity-notes/unity-notes" "$STAGE/bin/unity-notes"
install -m 755 "$ROOT/apps/unity-archiver/unity-archiver" "$STAGE/bin/unity-archiver"
install -m 755 "$ROOT/apps/unity-media-player/unity-media-player" "$STAGE/bin/unity-media-player"
install -m 755 "$ROOT/apps/unity-tweak-tool/unity-tweak-tool" "$STAGE/bin/unity-tweak-tool"
install -m 755 "$ROOT/apps/unity-clock/unity-clock" "$STAGE/bin/unity-clock"
install -m 755 "$ROOT/apps/unity-terminal/unity-terminal" "$STAGE/bin/unity-terminal"
ln -sf "$PREFIX/bin/unity-terminal" "$STAGE/bin/gnome-terminal"
ln -sf "$PREFIX/bin/unity-terminal" "$STAGE/bin/x-terminal-emulator"

valac -X -w --pkg gtk+-3.0 --pkg gio-2.0 --pkg gio-unix-2.0 --pkg gdk-3.0 --pkg cairo --pkg gtk-layer-shell-0 \
  -o "$STAGE/libexec/unity-desktop" \
  "$ROOT/apps/unity-files/unity-desktop.vala"

valac -X -w --pkg gtk+-3.0 --pkg gio-2.0 --pkg gdk-3.0 \
  -X -lm \
  -o "$STAGE/bin/unity-calculator" \
  "$ROOT/apps/unity-calculator/unity-calculator.vala"

install -m 755 "$ROOT/apps/unity-gestures/unity-78-gestures" "$STAGE/libexec/unity-78-gestures"
install -m 755 "$ROOT/session/unity-78-session-manager" "$STAGE/libexec/unity-78-session-manager"
install -m 755 "$ROOT/session/unity-78-media-keys" "$STAGE/libexec/unity-78-media-keys"
install -m 755 "$ROOT/apps/unity-clipboard-emoji/unity-clipboard-emoji" "$STAGE/libexec/unity-78-clipboard-emoji"
install -m 755 "$ROOT/apps/unity-panel-shell/unity-78-panel-shell" "$STAGE/libexec/unity-78-panel-shell"
gcc -O2 -shared -fPIC -Wall -Wno-deprecated-declarations \
  "$ROOT/indicators/control-center-indicator/libcontrolcenter.c" \
  $(pkg-config --cflags --libs indicator3-0.4 gtk+-3.0 gio-2.0) \
  -o "$STAGE/lib/indicators3/7/libcontrolcenter.so"

echo "=== [7/7] Building Native Rust Wayland Compositor (unity-compositor, Smithay 0.7) ==="
(
  cd "$ROOT/wayland-rs"
  CARGO_TARGET_DIR="$BUILD_DIR/wayland-rs-target" cargo build --release
  install -m 755 "$BUILD_DIR/wayland-rs-target/release/unity-compositor" "$STAGE/bin/unity-compositor"
)
install -m 755 "$ROOT/wayland/unity-7.8-wayland-session" "$STAGE/bin/unity-7.8-wayland-session"

install -m 644 "$ROOT/apps/applications"/unity-*.desktop "$STAGE/share/applications/"
install -m 644 "$ROOT/apps/unity-notes/unity-notes.desktop" "$STAGE/share/applications/"
install -m 644 "$ROOT/apps/unity-archiver/unity-archiver.desktop" "$STAGE/share/applications/"
install -m 644 "$ROOT/apps/unity-media-player/unity-media-player.desktop" "$STAGE/share/applications/"
install -m 644 "$ROOT/apps/unity-terminal/unity-terminal.desktop" "$STAGE/share/applications/"
install -m 644 "$ROOT/apps/mua/mua-demo.desktop" "$STAGE/share/applications/"
install -d "$STAGE/etc/xdg/autostart"
install -m 644 "$ROOT/session/autostart/nemo-unity-autostart.desktop" "$STAGE/etc/xdg/autostart/nemo-unity-autostart.desktop"

echo "ALL_UNITY_781_BUILT_OK -> $STAGE"
