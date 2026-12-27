#!/usr/bin/env bash
# Unity 7.8 Standalone Multi-Distro Dependency Installer (Bare-Bones Server Ready)
# Installs ONLY low-level build + graphical runtime dependencies needed to compile
# and run Unity 7.8 from a minimal server install — ZERO gnome-session, gnome-shell,
# gnome-control-center, unity-settings-daemon, or legacy Unity 7.7 desktop packages.
#
# Supported package managers: apt-get (Ubuntu/Debian), dnf (Fedora/RHEL),
#                             pacman (Arch/Manjaro), zypper (openSUSE).
set -euo pipefail

PREFIX="${PREFIX:-/opt/unity-7.8}"
TARGET_USER="${SUDO_USER:-$USER}"
INSTALL_DM="${INSTALL_DM:-1}"
INSTALL_WAYLAND_DEPS="${INSTALL_WAYLAND_DEPS:-1}"

if [ "$(id -u)" -ne 0 ]; then
  echo "Please run as root (e.g. sudo $0)." >&2
  exit 1
fi

install_apt() {
  export DEBIAN_FRONTEND=noninteractive
  apt-get update

  # Core build toolchain + Unity 7.8 Shell (Compiz + Nux + BAMF + Dee + HUD + AppMenu)
  local build_pkgs=(
    build-essential git rsync curl ca-certificates
    cmake cmake-extras autoconf automake libtool autotools-dev
    intltool pkg-config valac gettext xsltproc libxml2-utils
    ninja-build meson gobject-introspection
    compiz-dev libcompizconfig0-dev libnux-4.0-dev libbamf3-dev
    libdee-dev libunity-dev libunity-misc-dev libgeis-dev
    libindicator3-dev libido3-0.1-dev libdbusmenu-glib-dev libdbusmenu-gtk3-dev
    libzeitgeist-2.0-dev libgtk-3-dev libgdk-pixbuf-2.0-dev
    libappstream-glib-dev libboost-dev libjson-glib-dev libnotify-dev
    libpam0g-dev libsigc++-2.0-dev libstartup-notification0-dev
    libxcb-icccm4-dev libxfixes-dev libxi-dev libxtst-dev
    libxft-dev libxkbfile-dev libatk1.0-dev libatk-bridge2.0-dev
    libgl1-mesa-dev libglu1-mesa-dev libxrandr-dev libxxf86vm-dev
    libxcomposite-dev libxdamage-dev libxml2-dev gsettings-desktop-schemas-dev
    libdbus-glib-1-dev libappindicator3-dev libcolumbus1-dev
    libdbusmenu-jsonloader-dev libgee-0.8-dev libgirepository1.0-dev
    libgstreamer1.0-dev libgudev-1.0-dev libsqlite3-dev libcrypt-dev
    libgtk-layer-shell-dev libpolkit-gobject-1-dev
  )

  # Bare-bones server graphical/audio/network/BT/cloud/MUA runtime (ZERO GNOME/Unity 7.7 DE)
  local runtime_pkgs=(
    xserver-xorg-core xserver-xorg-input-libinput xwayland
    x11-xserver-utils x11-utils xinit xsettingsd
    compiz compiz-core compiz-plugins-default compiz-plugins-extra
    bamfdaemon dconf-cli dconf-gsettings-backend gsettings-desktop-schemas
    dbus-user-session dbus-x11 libgtk-3-bin libglib2.0-bin desktop-file-utils xdg-utils
    appmenu-gtk3-module appmenu-gtk2-module libgtk-nocsd0
    pipewire pipewire-pulse wireplumber libspa-0.2-bluetooth
    network-manager bluez upower power-profiles-daemon udisks2
    gvfs gvfs-backends gvfs-fuse rclone
    polkitd mate-polkit
    dmz-cursor-theme fonts-ubuntu fonts-dejavu-core
    python3 python3-gi python3-gi-cairo python3-yaml python3-requests python3-bs4
    gir1.2-gtk-3.0 gir1.2-nm-1.0 gir1.2-appindicator3-0.1 gir1.2-vte-2.91
    gir1.2-gstreamer-1.0 gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly
  )

  if [ "$INSTALL_WAYLAND_DEPS" = "1" ]; then
    build_pkgs+=(
      rustc cargo libdrm-dev libgbm-dev libinput-dev libseat-dev
      libudev-dev libegl-dev libgles-dev libwayland-dev libxkbcommon-dev
    )
  fi

  if [ "$INSTALL_DM" = "1" ]; then
    runtime_pkgs+=(lightdm lightdm-gtk-greeter)
  fi

  # Install packages cleanly, skipping any optional package unavailable on older/newer releases
  local to_install=()
  for p in "${build_pkgs[@]}" "${runtime_pkgs[@]}"; do
    if apt-cache show "$p" >/dev/null 2>&1; then
      to_install+=("$p")
    else
      echo "  [note] optional apt package not found in repos, skipping: $p"
    fi
  done
  apt-get install -y --no-install-recommends "${to_install[@]}"

  # Enable core system daemons on bare-bones server installs
  for svc in NetworkManager bluetooth upower power-profiles-daemon; do
    systemctl enable --now "$svc" 2>/dev/null || true
  done
  if [ "$INSTALL_DM" = "1" ]; then
    systemctl enable lightdm 2>/dev/null || true
  fi
}

install_dnf() {
  dnf install -y \
    @development-tools git rsync curl cmake autoconf automake libtool \
    intltool pkgconf-pkg-config vala gettext libxslt libxml2 ninja-build meson \
    gobject-introspection-devel gtk3-devel gdk-pixbuf2-devel json-glib-devel \
    libnotify-devel pam-devel libsigc++20-devel startup-notification-devel \
    boost-devel libXrandr-devel libXcomposite-devel libXdamage-devel \
    libXfixes-devel libXi-devel libXtst-devel libXft-devel libxkbfile-devel \
    mesa-libGL-devel mesa-libGLU-devel gsettings-desktop-schemas-devel \
    gtk-layer-shell-devel polkit-devel sqlite-devel libgee-devel \
    gstreamer1-devel libgudev-devel \
    xorg-x11-server-Xorg xorg-x11-server-Xwayland xrandr xrdb xsetroot xhost xprop xsettingsd \
    compiz compiz-devel compiz-plugins-main compiz-plugins-extra \
    dbus-x11 dconf desktop-file-utils xdg-utils \
    pipewire pipewire-pulseaudio wireplumber NetworkManager bluez upower power-profiles-daemon \
    udisks2 gvfs gvfs-fuse rclone polkit mate-polkit \
    dejavu-sans-fonts python3-gobject python3-cairo python3-pyyaml python3-requests python3-beautifulsoup4 \
    vte291 gstreamer1-plugins-good \
    rust cargo libdrm-devel mesa-libgbm-devel libinput-devel libseat-devel systemd-devel wayland-devel libxkbcommon-devel || true
  if [ "$INSTALL_DM" = "1" ]; then
    dnf install -y lightdm lightdm-gtk || true
    systemctl enable lightdm 2>/dev/null || true
  fi
  for svc in NetworkManager bluetooth upower power-profiles-daemon; do
    systemctl enable --now "$svc" 2>/dev/null || true
  done
}

install_pacman() {
  pacman -Sy --needed --noconfirm \
    base-devel git rsync curl cmake autoconf automake libtool intltool \
    pkgconf vala gettext libxslt libxml2 ninja meson gobject-introspection \
    gtk3 gdk-pixbuf2 json-glib libnotify pam libsigc++ startup-notification \
    boost libxrandr libxcomposite libxdamage libxfixes libxi libxtst libxft libxkbfile \
    mesa glu gsettings-desktop-schemas gtk-layer-shell polkit sqlite libgee \
    gstreamer libgudev xorg-server xorg-xwayland xorg-xrandr xorg-xrdb xorg-xsetroot \
    xorg-xhost xorg-xprop xsettingsd dbus dconf desktop-file-utils xdg-utils \
    pipewire pipewire-pulse wireplumber networkmanager bluez bluez-utils upower \
    power-profiles-daemon udisks2 gvfs rclone mate-polkit ttf-dejavu \
    python-gobject python-cairo python-yaml python-requests python-beautifulsoup4 \
    vte3 gst-plugins-good rust libdrm libinput seatd wayland libxkbcommon || true
  if [ "$INSTALL_DM" = "1" ]; then
    pacman -S --needed --noconfirm lightdm lightdm-gtk-greeter || true
    systemctl enable lightdm 2>/dev/null || true
  fi
  for svc in NetworkManager bluetooth upower power-profiles-daemon; do
    systemctl enable --now "$svc" 2>/dev/null || true
  done
}

install_zypper() {
  zypper --non-interactive install -y \
    gcc gcc-c++ make git rsync curl cmake autoconf automake libtool intltool \
    pkg-config vala gettext-tools libxslt-tools libxml2-tools ninja meson \
    gobject-introspection-devel gtk3-devel gdk-pixbuf-devel json-glib-devel \
    libnotify-devel pam-devel libsigc++2-devel startup-notification-devel \
    libboost_headers-devel libXrandr-devel libXcomposite-devel libXdamage-devel \
    libXfixes-devel libXi-devel libXtst-devel libXft-devel libxkbfile-devel \
    Mesa-libGL-devel glu-devel gsettings-desktop-schemas-devel gtk-layer-shell-devel \
    polkit-devel sqlite3-devel libgee-devel gstreamer-devel libgudev-1_0-devel \
    xorg-x11-server xorg-x11-server-wayland xrandr xrdb xsetroot xhost xprop xsettingsd \
    dbus-1-x11 dconf desktop-file-utils xdg-utils \
    pipewire pipewire-pulseaudio wireplumber NetworkManager bluez upower power-profiles-daemon \
    udisks2 gvfs gvfs-backends rclone polkit mate-polkit dejavu-fonts \
    python3-gobject python3-gobject-cairo python3-PyYAML python3-requests python3-beautifulsoup4 \
    typelib-1_0-Vte-2_91 rust cargo libdrm-devel libgbm-devel libinput-devel libseat-devel wayland-devel libxkbcommon-devel || true
  if [ "$INSTALL_DM" = "1" ]; then
    zypper --non-interactive install -y lightdm lightdm-gtk-greeter || true
    systemctl enable lightdm 2>/dev/null || true
  fi
}

if command -v apt-get >/dev/null 2>&1; then
  install_apt
elif command -v dnf >/dev/null 2>&1; then
  install_dnf
elif command -v pacman >/dev/null 2>&1; then
  install_pacman
elif command -v zypper >/dev/null 2>&1; then
  install_zypper
else
  echo "Unsupported package manager. Install GTK3, Compiz, Nux, Python3-GI, PipeWire, NetworkManager, BlueZ, and Rust manually." >&2
  exit 1
fi

mkdir -p "$PREFIX"
if id "$TARGET_USER" >/dev/null 2>&1; then
  chown -R "$TARGET_USER:$TARGET_USER" "$PREFIX"
fi
echo "Unity 7.8 standalone bare-bones dependencies installed and $PREFIX prepared."
