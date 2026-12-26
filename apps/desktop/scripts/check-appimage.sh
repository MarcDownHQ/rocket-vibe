#!/bin/sh
# Usage: scripts/check-appimage.sh <AppImage> [screenshots folder]
#
# Runs as root in a bare Ubuntu container, without GTK or GStreamer: the voice
# sidecar starts, sample messages are drawn, audio and video play, and the app
# is still running after a while. It needs a Vulkan driver, here Mesa's software
# one as desktops have it, which draws nothing before 24.04.
set -e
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
apt-get install -y -qq xvfb imagemagick ca-certificates mesa-vulkan-drivers > /dev/null
if ldconfig -p | grep -q 'libgtk-4\|libadwaita\|libgstreamer'; then fail "GTK or GStreamer is on this system"; fi
chmod +x "$image"

# The sidecars where the app looks for them ($SHARUN_DIR/bin), running on this glibc.
"$image" --appimage-extract > /dev/null
squashfs-root/bin/rv-voice --version
squashfs-root/bin/rv-screen-audio --version
rm -rf squashfs-root

sh "$here/scripts/check-gallery.sh" "$image" "$shots"
