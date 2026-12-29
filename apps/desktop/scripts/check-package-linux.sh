#!/bin/sh
# Usage: scripts/check-package-linux.sh <folder of one package> [screenshots folder]
#
# Runs as root in a new container of the distribution: the package installs with
# the distribution's package manager, every library it needs is found, the files
# are as packaged, the voice sidecar runs, sample messages are drawn, and audio
# and video play, on Mesa's software Vulkan driver.
set -eu
packages=$(realpath "$1")
shots=${2:-/tmp}
desktop=$(cd "$(dirname "$0")/.." && pwd)

fail() {
  echo "::error::$1"
  exit 1
}

if command -v apt-get >/dev/null; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update -qq
  apt-get install -y -qq "$packages"/*.deb >/dev/null
  dpkg -V rocket-vibe
  apt-get install -y -qq xvfb imagemagick >/dev/null
elif command -v dnf >/dev/null; then
  dnf install -y -q "$packages"/*.rpm >/dev/null
  rpm -V rocket-vibe
  dnf install -y -q xorg-x11-server-Xvfb ImageMagick >/dev/null
else
  pacman -Syu --noconfirm vulkan-swrast gst-libav xorg-server-xvfb imagemagick >/dev/null
  pacman -U --noconfirm "$packages"/*.pkg.tar.zst >/dev/null
  pacman -Qkk rocket-vibe
fi

missing=$(ldd /usr/bin/rocket-vibe /usr/bin/rocket-vibe-web /usr/bin/rv-voice /usr/bin/rv-screen-audio | grep "not found" || true)
[ -z "$missing" ] || fail "$missing"
rv-voice --version
test -f /usr/share/dbus-1/services/com.rocketvibe.app.service
test -f /usr/share/applications/com.rocketvibe.app.desktop
command -v "$(sed -n 's/^Exec=\([^ ]*\).*/\1/p' /usr/share/applications/com.rocketvibe.app.desktop | head -1)"
sh "$desktop/scripts/check-gallery.sh" rocket-vibe "$shots"
