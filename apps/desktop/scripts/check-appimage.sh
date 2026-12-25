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
mkdir -p "$shots"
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

Xvfb :99 -screen 0 1100x750x24 > /dev/null 2>&1 &
media="$here/tests/media"
export DISPLAY=:99 HOME="$work/home" RV_SMOKE_GALLERY=1
export RV_SMOKE_MEDIA="$media/voice.ogg|$media/voice.m4a|$media/video.mp4"
mkdir -p "$HOME"
sleep 2
"$image" > gallery.log 2>&1 &
app=$!
sleep 25
import -window root "$shots/gallery.png"
cat gallery.log
kill -0 "$app" 2> /dev/null || fail "the AppImage exited"
[ "$(identify -format %k "$shots/gallery.png")" -gt 100 ] || fail "nothing was drawn"
if grep -q panicked gallery.log; then fail "a panic was logged"; fi
[ "$(grep -c "smoke: media .* ok" gallery.log)" = 3 ] || fail "audio or video did not play"
kill "$app"
