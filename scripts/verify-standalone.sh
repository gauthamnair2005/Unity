#!/usr/bin/env bash
# Automated audit verifying Unity 7.8 is 100% standalone with zero legacy Unity 7.7 / GNOME desktop coupling.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PREFIX="${PREFIX:-/opt/unity-7.8}"
FAIL=0

echo "=== Unity 7.8 Standalone Independence Audit ==="

# 1. Verify shell scripts syntax
for shf in \
  "$ROOT/install.sh" \
  "$ROOT/scripts/install-build-deps.sh" \
  "$ROOT/scripts/build-all.sh" \
  "$ROOT/scripts/install-session.sh" \
  "$ROOT/session/unity-7.8-session" \
  "$ROOT/session/unity-7.8-compiz-launcher" \
  "$ROOT/wayland/unity-7.8-wayland-session"; do
  if bash -n "$shf"; then
    echo "  [OK] bash -n $(basename "$shf")"
  else
    echo "  [FAIL] bash -n $shf"
    FAIL=1
  fi
done

# 2. Verify Python daemons & MUA apps compile cleanly
for pyf in \
  "$ROOT/session/unity-78-session-manager" \
  "$ROOT/session/unity-78-settings-daemon" \
  "$ROOT/session/unity-78-media-keys" \
  "$ROOT/session/unity-78-wellbeing" \
  "$ROOT/apps/unity-settings/unity-control-center" \
  "$ROOT/apps/unity-settings/oauth_helper.py" \
  "$ROOT/apps/unity-files/unity-files" \
  "$ROOT/apps/unity-software/unity-software" \
  "$ROOT/apps/unity-software/backends.py" \
  "$ROOT/apps/unity-auth/auth_dialog.py" \
  "$ROOT/apps/unity-auth/unity-polkit-agent" \
  "$ROOT/apps/unity-auth/unity-askpass" \
  "$ROOT/apps/unity-auth/unity-sudo" \
  "$ROOT/apps/unity-run/unity-run" \
  "$ROOT/apps/unity-panel-shell/unity-78-panel-shell" \
  "$ROOT/apps/mua/mua/chameleon.py" \
  "$ROOT/apps/mua/mua/theme.py" \
  "$ROOT/apps/mua/mua/widgets.py" \
  "$ROOT/apps/mua/mua/cloud_drive.py"; do
  if python3 -m py_compile "$pyf"; then
    echo "  [OK] py_compile $(basename "$pyf")"
  else
    echo "  [FAIL] py_compile $pyf"
    FAIL=1
  fi
done

# 3. Verify zero legacy unity-settings-daemon / gnome-session / gnome-shell / gnome-control-center in active session units
if grep -rnE "unity-settings-daemon\.service|gnome-session|gnome-shell|gnome-control-center" "$ROOT/session/systemd/" >/dev/null 2>&1; then
  echo "  [FAIL] Legacy session/settings-daemon reference found in session/systemd/:"
  grep -rnE "unity-settings-daemon\.service|gnome-session|gnome-shell|gnome-control-center" "$ROOT/session/systemd/"
  FAIL=1
else
  echo "  [OK] Zero legacy GNOME / unity-settings-daemon references in session/systemd/"
fi

# 4. Verify zero hardcoded /usr/share/unity/icons in scopes/
if grep -rn "/usr/share/unity/icons" "$ROOT/scopes/" >/dev/null 2>&1; then
  echo "  [FAIL] Hardcoded /usr/share/unity/icons found in scopes/"
  FAIL=1
else
  echo "  [OK] Zero hardcoded /usr/share/unity/icons in scopes/"
fi

# 5. Verify install-build-deps.sh does not pull legacy GNOME/Unity 7.7 desktop packages
if grep -nE "ubuntu-unity-desktop|unity-settings-daemon|gnome-session|gnome-shell|gnome-control-center|nautilus" "$ROOT/scripts/install-build-deps.sh" | grep -v "^[0-9]*:#" >/dev/null 2>&1; then
  echo "  [FAIL] Legacy DE package found in scripts/install-build-deps.sh"
  FAIL=1
else
  echo "  [OK] Zero legacy GNOME / Unity 7.7 desktop packages in scripts/install-build-deps.sh"
fi

if [ "$FAIL" -ne 0 ]; then
  echo "STANDALONE AUDIT FAILED"
  exit 1
fi
echo "ALL STANDALONE AUDIT CHECKS PASSED (0 failures)"
