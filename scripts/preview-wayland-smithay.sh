#!/usr/bin/env bash
# Live Nested Smithay Preview for Unity 7.8 (Wayland)
# Opens our Rust Wayland compositor (Smithay + hardware Intel GLAMOR Xwayland) in a window
# on your current desktop and boots an isolated Unity 7.8 session (Compiz + Nux + Panel +
# Indicators + Desktop + HUD) inside a private dbus-run-session so your live :0 desktop
# is never disturbed. Close the Smithay window to exit cleanly.
set -euo pipefail

PREFIX="/opt/unity-7.8"
LOG_FILE="/tmp/unity_smithay_live.log"

pkill -f "unity-compositor --nested" 2>/dev/null || true
sleep 0.2

DISPLAY="${DISPLAY:-:0}" RUST_LOG="${RUST_LOG:-info}" \
  "${PREFIX}/bin/unity-compositor" --nested --host-unity >"${LOG_FILE}" 2>&1 &
COMP_PID=$!

DBUS_PID=""
cleanup() {
  if [[ -n "${DBUS_PID}" ]]; then
    kill -- "-${DBUS_PID}" 2>/dev/null || kill "${DBUS_PID}" 2>/dev/null || true
  fi
  kill "${COMP_PID}" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

# Wait for hosted hardware GLAMOR Xwayland socket + Xauthority cookie
XDISP=""
XAUTH=""
for _ in $(seq 1 40); do
  if ! kill -0 "${COMP_PID}" 2>/dev/null; then
    echo "unity-compositor exited early. See ${LOG_FILE}:"
    tail -n 30 "${LOG_FILE}"
    exit 1
  fi
  LINE=$(grep -m1 "Nested Xwayland ready at DISPLAY=" "${LOG_FILE}" 2>/dev/null || true)
  if [[ -n "${LINE}" ]]; then
    XDISP=$(sed -n 's/.*DISPLAY=\(:[0-9]\+\).*/\1/p' <<<"${LINE}")
    XAUTH=$(sed -n 's/.*XAUTHORITY=Some("\([^"]*\)").*/\1/p' <<<"${LINE}")
    if [[ -n "${XDISP}" && -S "/tmp/.X11-unix/X${XDISP#:}" ]]; then
      sleep 0.8
      break
    fi
  fi
  sleep 0.25
done

if [[ -z "${XDISP}" ]]; then
  echo "Timed out waiting for hosted Xwayland. See ${LOG_FILE}"
  exit 1
fi

echo "Smithay Wayland window open — hosted GLAMOR Xwayland on DISPLAY=${XDISP} (XAUTHORITY=${XAUTH})"
echo "Starting isolated Unity 7.8 session inside Smithay (close the window to exit)..."

setsid env -u DBUS_SESSION_BUS_ADDRESS \
  DISPLAY="${XDISP}" \
  XAUTHORITY="${XAUTH}" \
  GDK_BACKEND="x11" \
  QT_QPA_PLATFORM="xcb" \
  PATH="${PREFIX}/bin:${PATH}" \
  LD_LIBRARY_PATH="${PREFIX}/lib${LD_LIBRARY_PATH:+:${LD_LIBRARY_PATH}}" \
  XDG_DATA_DIRS="${PREFIX}/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}" \
  XDG_CONFIG_DIRS="${PREFIX}/etc/xdg:${XDG_CONFIG_DIRS:-/etc/xdg}" \
  XDG_CURRENT_DESKTOP="Unity:Unity78:Unity7:ubuntu" \
  DESKTOP_SESSION="unity-7.8" \
  UBUNTU_MENUPROXY=1 \
  APPMENU_DISPLAY_BOTH=0 \
  GTK_MODULES="appmenu-gtk-module" \
  COMPIZ_CONFIG_PROFILE="unity-7.8" \
  COMPIZ_PLUGIN_DIR="${PREFIX}/lib/compiz" \
  COMPIZ_METADATA_PATH="${PREFIX}/share/compiz" \
  UNITY_DEFAULT_PROFILE="unity-7.8" \
  UNITY_78_SESSION=1 \
  UNITY_78_WAYLAND_HOSTED=1 \
  dbus-run-session -- bash -c "
    ${PREFIX}/libexec/unity-desktop >/tmp/unity_smithay_desktop.log 2>&1 &
    ${PREFIX}/lib/indicator-datetime/indicator-datetime-service >/dev/null 2>&1 &
    ${PREFIX}/lib/indicator-power/indicator-power-service >/dev/null 2>&1 &
    ${PREFIX}/lib/indicator-sound/indicator-sound-service >/dev/null 2>&1 &
    ${PREFIX}/lib/indicator-session/indicator-session-service >/dev/null 2>&1 &
    ${PREFIX}/libexec/indicator-network/indicator-network-service >/dev/null 2>&1 &
    ${PREFIX}/libexec/indicator-keyboard/indicator-keyboard-service >/dev/null 2>&1 &
    ${PREFIX}/libexec/indicator-application/indicator-application-service >/dev/null 2>&1 &
    ${PREFIX}/lib/hud/window-stack-bridge >/dev/null 2>&1 &
    ${PREFIX}/lib/hud/hud-service >/dev/null 2>&1 &
    sleep 0.4
    ${PREFIX}/lib/unity/unity-panel-service >/tmp/unity_smithay_panel.log 2>&1 &
    sleep 0.3
    exec ${PREFIX}/libexec/unity-7.8-compiz-launcher >/tmp/unity_smithay_compiz.log 2>&1
  " &
DBUS_PID=$!

wait "${COMP_PID}"
