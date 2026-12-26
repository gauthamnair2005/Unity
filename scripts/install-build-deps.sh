#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-/opt/unity-7.8}"
TARGET_USER="${SUDO_USER:-$USER}"

apt-get update
apt-get install -y \
  cmake cmake-extras autoconf automake libtool autotools-dev \
  gnome-common intltool pkg-config valac gettext xsltproc \
  libxml2-utils ninja-build meson gtk-doc-tools gobject-introspection \
  compiz-dev libcompizconfig0-dev libnux-4.0-dev libbamf3-dev \
  libdee-dev libunity-dev libunity-misc-dev libgeis-dev \
  libindicator3-dev libido3-0.1-dev libdbusmenu-glib-dev \
  libdbusmenu-gtk3-dev libzeitgeist-2.0-dev libunity-settings-daemon-dev \
  unity-settings-daemon-dev libgnome-desktop-3-dev libgtk-3-dev \
  libappstream-glib-dev libboost-dev libjson-glib-dev libnotify-dev \
  libpam0g-dev libsigc++-2.0-dev libstartup-notification0-dev \
  libxcb-icccm4-dev libxfixes-dev libxi-dev libxtst-dev \
  libxft-dev libxkbfile-dev libatk1.0-dev libatk-bridge2.0-dev \
  libgl1-mesa-dev libglu1-mesa-dev libxrandr-dev libxxf86vm-dev \
  libxcomposite-dev libxdamage-dev libxml2-dev gsettings-desktop-schemas-dev \
  libnm-dev libnma-dev libpulse-dev libupower-glib-dev \
  libcups2-dev libaccountsservice-dev libgeonames-dev libtimezonemap1-dev \
  libgnomekbd-dev libxklavier-dev libgtop2-dev libwacom-dev \
  libcolord-dev libgnome-bluetooth-3.0-dev libcanberra-gtk3-dev \
  libpwquality-dev libmm-glib-dev libkrb5-dev libibus-1.0-dev \
  fcitx-libs-dev libpolkit-gobject-1-dev libgnome-menu-3-dev \
  libdbus-glib-1-dev libgdk-pixbuf-2.0-dev \
  libappindicator3-dev libcolumbus1-dev libdbusmenu-jsonloader-dev \
  libdbusmenu-qt5-dev libdee-qt5-dev libecal2.0-dev libedataserver1.2-dev \
  libgee-0.8-dev libgirepository1.0-dev libgsettings-qt-dev \
  libgstreamer1.0-dev libgudev-1.0-dev libical-dev \
  liblightdm-gobject-dev libmessaging-menu-dev libproperties-cpp-dev \
  libunity-api-dev libwhoopsie-dev lightdm-vala \
  qtbase5-dev qtbase5-dev-tools qtdeclarative5-dev qtdeclarative5-dev-tools \
  libsqlite3-dev libaccounts-glib-dev accountsservice-ubuntu-schemas libcrypt-dev libgtk-layer-shell-dev \
  rustc cargo libdrm-dev libgbm-dev libinput-dev libseat-dev libudev-dev libegl-dev libgles-dev libwayland-dev libxkbcommon-dev \
  python3-bs4 python3-requests python3-gi gir1.2-nm-1.0 gir1.2-appindicator3-0.1 \
  gir1.2-gstreamer-1.0 gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly

mkdir -p "$PREFIX"
if id "$TARGET_USER" >/dev/null 2>&1; then
  chown -R "$TARGET_USER:$TARGET_USER" "$PREFIX"
fi
echo "Unity 7.8 build dependencies installed and $PREFIX prepared."
