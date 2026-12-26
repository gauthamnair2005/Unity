#!/usr/bin/env bash
# Unified Unity 7.8 Builder
# Compiles Unity 7.8 shell, Control Center, Indicators, Scopes, and Shims into PREFIX.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PREFIX="${PREFIX:-/opt/unity-legacy}"
BUILD_DIR="${BUILD_DIR:-$ROOT/build}"
JOBS="${JOBS:-$(nproc)}"

export PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig:$PREFIX/share/pkgconfig:${PKG_CONFIG_PATH:-}"
export PATH="$PREFIX/bin:$PATH"

mkdir -p "$BUILD_DIR" "$PREFIX"/{bin,lib,libexec,share/unity/icons,share/unity/scopes,share/applications}

echo "=== [1/5] Building Unity 7.8 Shell (Compiz + Nux + Dash + HUD) ==="
cmake -S "$ROOT/unity" -B "$BUILD_DIR/unity" -G Ninja \
  -DCMAKE_INSTALL_PREFIX="$PREFIX" \
  -DCMAKE_BUILD_TYPE=Release \
  -DENABLE_UNIT_TESTS=OFF \
  -DCOMPIZ_PLUGIN_INSTALL_TYPE=package \
  -DCMAKE_POLICY_VERSION_MINIMUM=3.5
ninja -C "$BUILD_DIR/unity" -j"$JOBS"
ninja -C "$BUILD_DIR/unity" install

echo "=== [2/5] Building Legacy Unity Control Center ==="
mkdir -p "$BUILD_DIR/unity-control-center"
(
  cd "$ROOT/unity-control-center"
  if [ ! -x ./configure ]; then
    NOCONFIGURE=1 ./autogen.sh
  fi
  ./configure --prefix="$PREFIX" --libexecdir="$PREFIX/libexec" --disable-static --disable-update-mimedb
  make -j"$JOBS"
  make install
)

echo "=== [3/5] Building Panel Indicators & HUD ==="
for cind in hud indicator-datetime indicator-power indicator-session indicator-sound; do
  if [ -f "$ROOT/indicators/$cind/CMakeLists.txt" ]; then
    echo "--- CMake indicator: $cind ---"
    cmake -S "$ROOT/indicators/$cind" -B "$BUILD_DIR/$cind" -G Ninja \
      -DCMAKE_INSTALL_PREFIX="$PREFIX" \
      -DCMAKE_INSTALL_LIBEXECDIR="$PREFIX/libexec" \
      -DENABLE_TESTS=OFF \
      -DCMAKE_POLICY_VERSION_MINIMUM=3.5
    ninja -C "$BUILD_DIR/$cind" -j"$JOBS"
    ninja -C "$BUILD_DIR/$cind" install
  fi
done

for aind in indicator-application indicator-appmenu indicator-bluetooth indicator-keyboard indicator-notifications indicator-printers; do
  if [ -d "$ROOT/indicators/$aind" ]; then
    echo "--- Autotools indicator: $aind ---"
    (
      cd "$ROOT/indicators/$aind"
      if [ ! -x ./configure ]; then
        NOCONFIGURE=1 ./autogen.sh || autoreconf -fi
      fi
      ./configure --prefix="$PREFIX" --libexecdir="$PREFIX/libexec" --disable-static
      make -j"$JOBS"
      make install
    )
  fi
done

# Native AppIndicator3 + libnm Network Indicator
install -d "$PREFIX/libexec/indicator-network"
install -m 755 "$ROOT/indicators/indicator-network/indicator-network-service" \
  "$PREFIX/libexec/indicator-network/indicator-network-service"

echo "=== [4/5] Building Scopes Host, Home Order Shim & Daemons ==="
valac --pkg unity --pkg gio-2.0 --pkg gio-unix-2.0 --pkg json-glib-1.0 --pkg posix \
  -o "$PREFIX/libexec/unity-legacy-scope-host" \
  "$ROOT/scopes/unity-legacy-scope-host.vala"

gcc -shared -fPIC -O2 -Wall $(pkg-config --cflags --libs gio-2.0) -ldl -lpthread \
  -o "$PREFIX/lib/libunity-legacy-home-order.so" \
  "$ROOT/scopes/unity-legacy-home-order.c"

install -m 755 "$ROOT/scopes/unity-legacy-scope-daemon" "$PREFIX/libexec/unity-legacy-scope-daemon"
install -m 755 "$ROOT/scopes/unity-legacy-scope-backend.py" "$PREFIX/libexec/unity-legacy-scope-backend.py"
install -m 755 "$ROOT/scopes/unity-legacy-music-player" "$PREFIX/libexec/unity-legacy-music-player"
install -m 755 "$ROOT/scopes/unity-legacy-dash-cleaner" "$PREFIX/libexec/unity-legacy-dash-cleaner"
install -m 755 "$ROOT/scopes/unity-legacy-bghash-sync" "$PREFIX/libexec/unity-legacy-bghash-sync"
install -m 755 "$ROOT/scopes/unity-legacy-dash-clean" "$PREFIX/bin/unity-legacy-dash-clean"

echo "=== [5/5] Installing Scope Definitions, Provider Icons & Desktop Files ==="
rsync -a "$ROOT/scopes/scope-definitions/" "$PREFIX/share/unity/scopes/"
install -m 644 "$ROOT/scopes/icons"/provider-*.svg "$PREFIX/share/unity/icons/"
install -m 644 "$ROOT/scopes/applications/unity-dash-music.desktop" "$PREFIX/share/applications/unity-dash-music.desktop"

echo "Unity 7.8 built and installed to $PREFIX."
