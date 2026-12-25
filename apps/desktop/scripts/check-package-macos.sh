#!/bin/bash
# Usage: scripts/check-package-macos.sh
#
# Starts dist/RocketVibe.app on a CI machine as a user would, with Homebrew
# moved aside, and says what does not work: the voice sidecar, audio and
# video, the call window, the player, a soak, starting at login and in the
# background. RV_APP=gpui checks the GPUI app's bundle.
set -e
cd "$(dirname "$0")/.."

program="rocket-vibe-${RV_APP:-gtk}"
sudo mv /opt/homebrew /opt/homebrew-aside
app="$PWD/dist/RocketVibe.app"
"$app/Contents/MacOS/rv-voice" --version
"$app/Contents/MacOS/$program" rocketvibe://room/smoke > "$RUNNER_TEMP/app.log" 2>&1 &
pid=$!
sleep 10
alive=0
if kill -0 "$pid" 2>/dev/null; then alive=1; fi
screencapture -x "$RUNNER_TEMP/screenshot.png" || true
kill "$pid" 2>/dev/null || true
# Sample messages without a server: how text, emoji and times line up here.
sleep 2
media="$GITHUB_WORKSPACE/apps/desktop/tests/media"
RV_SMOKE_GALLERY=1 RV_SMOKE_MEDIA="$media/voice.ogg|$media/voice.m4a|$media/video.mp4" \
  "$app/Contents/MacOS/$program" > "$RUNNER_TEMP/gallery.log" 2>&1 &
gallery=$!
sleep 8
screencapture -x "$RUNNER_TEMP/gallery.png" || true
kill "$gallery" 2>/dev/null || true
cat "$RUNNER_TEMP/gallery.log"
if [ "$(grep -c "smoke: media .* ok" "$RUNNER_TEMP/gallery.log")" != 3 ]; then echo "::error::audio or video did not play"; alive=0; fi
# The call window: WKWebView in a window of the app, on the page it was given.
RV_SMOKE_GALLERY=1 RV_SMOKE_CALL=https://example.org/ "$app/Contents/MacOS/$program" > "$RUNNER_TEMP/call.log" 2>&1 &
call=$!
sleep 15
screencapture -x "$RUNNER_TEMP/call.png" || true
kill "$call" 2>/dev/null || true
cat "$RUNNER_TEMP/call.log"
if ! grep -q "native: call loaded https://example.org" "$RUNNER_TEMP/call.log"; then echo "::error::the call window did not load its page"; alive=0; fi
# The inline player: WKWebView laid over a frame of the list, on the embed page.
RV_SMOKE_GALLERY=1 RV_SMOKE_PLAYER=YouTube:aqz-KE-bpKQ "$app/Contents/MacOS/$program" > "$RUNNER_TEMP/player.log" 2>&1 &
player=$!
sleep 20
screencapture -x "$RUNNER_TEMP/player.png" || true
kill "$player" 2>/dev/null || true
cat "$RUNNER_TEMP/player.log"
if ! grep -q "native: player loaded https://player.rocket-vibe.invalid/" "$RUNNER_TEMP/player.log"; then echo "::error::the player did not load its page"; alive=0; fi
# Soak: rows, toasts and the badge churned for 45 s; the app must still be there, with no panic recorded.
RV_SMOKE_GALLERY=1 RV_SMOKE_SOAK=45 "$app/Contents/MacOS/$program" > "$RUNNER_TEMP/soak.log" 2>&1 &
soak=$!
sleep 55
soak_alive=0
if kill -0 "$soak" 2>/dev/null; then soak_alive=1; fi
kill "$soak" 2>/dev/null || true
grep smoke "$RUNNER_TEMP/soak.log" || true
crash="$HOME/.cache/rocket-vibe-rs/crash.log"
if [ -f "$crash" ]; then cat "$crash"; alive=0; fi
if [ "$soak_alive" = 0 ] || ! grep -q "soak survived" "$RUNNER_TEMP/soak.log"; then alive=0; fi
# Start at login: the launch agent is written, then taken away.
plist="$HOME/Library/LaunchAgents/com.rocketvibe.app.plist"
RV_SMOKE_AUTOSTART=on "$app/Contents/MacOS/$program" || alive=0
if ! grep -q -- "--background" "$plist" || ! plutil -lint "$plist"; then echo "::error::no launch agent"; alive=0; fi
RV_SMOKE_AUTOSTART=off "$app/Contents/MacOS/$program" || alive=0
if [ -f "$plist" ]; then echo "::error::the launch agent outlived its switch"; alive=0; fi
# Started in the background: running, without its window.
"$app/Contents/MacOS/$program" --background > "$RUNNER_TEMP/background.log" 2>&1 &
background=$!
sleep 8
if ! kill -0 "$background" 2>/dev/null || ! grep -q "started without the window" "$RUNNER_TEMP/background.log"; then
  cat "$RUNNER_TEMP/background.log"
  echo "::error::no background start"
  alive=0
fi
kill "$background" 2>/dev/null || true
sudo mv /opt/homebrew-aside /opt/homebrew
cat "$RUNNER_TEMP/app.log"
if [ "$alive" = 0 ]; then
  for report in ~/Library/Logs/DiagnosticReports/*rocket*; do
    [ -f "$report" ] && head -120 "$report"
  done
  echo "::error::the app exited at start"
  exit 1
fi
