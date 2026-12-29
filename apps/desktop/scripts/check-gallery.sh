#!/bin/sh
# Usage: scripts/check-gallery.sh <app> <screenshots folder>
#
# On a screen of its own, the app draws sample messages and plays audio and
# video, and is still running after a while.
set -eu
app=$1
shots=$2
media=$(cd "$(dirname "$0")/.." && pwd)/tests/media
work=$(mktemp -d)
mkdir -p "$shots" "$work/home"

fail() {
  echo "::error::$1"
  exit 1
}

Xvfb :99 -screen 0 1100x750x24 >/dev/null 2>&1 &
export DISPLAY=:99 HOME="$work/home" RV_SMOKE_GALLERY=1
export RV_SMOKE_MEDIA="$media/voice.ogg|$media/voice.m4a|$media/video.mp4"
sleep 2
"$app" >"$work/gallery.log" 2>&1 &
running=$!
sleep 25
import -window root "$shots/gallery.png"
cat "$work/gallery.log"
kill -0 "$running" 2>/dev/null || fail "the app exited"
[ "$(identify -format %k "$shots/gallery.png")" -gt 100 ] || fail "nothing was drawn"
if grep -q panicked "$work/gallery.log"; then fail "a panic was logged"; fi
[ "$(grep -c "smoke: media .* ok" "$work/gallery.log")" = 3 ] || fail "audio or video did not play"
kill "$running"
