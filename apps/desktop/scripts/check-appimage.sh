#!/bin/sh
# Usage: scripts/check-appimage.sh <AppImage> [screenshots folder]
#
# Runs as root in a bare Ubuntu container, without GTK or GStreamer: the voice
# sidecar starts, sample messages are drawn, audio and video play, and the app
# is still running after a while. The GTK app's runs on 22.04. RV_APP=gpui needs
# a Vulkan driver, here Mesa's software one as desktops have it, which draws
# nothing before 24.04.
set -e
: "${RV_APP:=gtk}"
here=$(cd "$(dirname "$0")/.." && pwd)
image=$(realpath "$1")
shots=${2:-$RUNNER_TEMP}
work=$(mktemp -d)
cd "$work"

fail() {
  echo "::error::$1"
  exit 1
}

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq xvfb imagemagick ca-certificates > /dev/null
if [ "$RV_APP" = gpui ]; then apt-get install -y -qq mesa-vulkan-drivers > /dev/null; fi
if ldconfig -p | grep -q 'libgtk-4\|libadwaita\|libgstreamer'; then fail "GTK or GStreamer is on this system"; fi
chmod +x "$image"

# The sidecars where the app looks for them ($SHARUN_DIR/bin), running on this glibc.
"$image" --appimage-extract > /dev/null
squashfs-root/bin/rv-voice --version
squashfs-root/bin/rv-screen-audio --version
rm -rf squashfs-root

sh "$here/scripts/check-gallery.sh" "$image" "$shots"
