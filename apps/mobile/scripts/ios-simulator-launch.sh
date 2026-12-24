#!/usr/bin/env bash
# Installs the app built by ios-simulator-build.sh in a simulator, launches it
# and fails if it is no longer running after a while: in Release a fatal
# JavaScript error aborts the process. Leaves a screenshot and the app's log.
#
#   scripts/ios-simulator-launch.sh <build directory> <output directory>
#
# IOS_SIMULATOR picks the simulator (a UDID), else the first iPhone of the
# newest installed iOS runtime. IOS_LAUNCH_SECONDS is the wait, 40 by default.
set -euo pipefail

build=${1:?usage: ios-simulator-launch.sh <build directory> <output directory>}
out=${2:?usage: ios-simulator-launch.sh <build directory> <output directory>}
app="$build/derived/Build/Products/Release-iphonesimulator/RocketVibe.app"
[ -d "$app" ] || { echo "no app at $app: run ios-simulator-build.sh first" >&2; exit 1; }
mkdir -p "$out"

bundle=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Info.plist")
device=${IOS_SIMULATOR:-$(xcrun simctl list devices available -j | node -e '
  const {devices} = JSON.parse(require("fs").readFileSync(0, "utf8"));
  const version = (runtime) => runtime.split("iOS-")[1].split("-").map(Number);
  const newestFirst = (a, b) => {
    const [x, y] = [version(a), version(b)];
    for (let i = 0; i < Math.max(x.length, y.length); i++) {
      if ((x[i] ?? 0) !== (y[i] ?? 0)) return (y[i] ?? 0) - (x[i] ?? 0);
    }
    return 0;
  };
  for (const runtime of Object.keys(devices).filter((r) => r.includes(".iOS-")).sort(newestFirst)) {
    const phone = devices[runtime].find((d) => d.name.startsWith("iPhone"));
    if (phone) { console.log(phone.udid); break; }
  }
')}
[ -n "$device" ] || { echo "no iPhone simulator available" >&2; exit 1; }

xcrun simctl bootstatus "$device" -b
xcrun simctl install "$device" "$app"
if [ "${IOS_NATIVE_SMOKE:-0}" = 1 ]; then
  report="$(xcrun simctl get_app_container "$device" "$bundle" data)/Documents/native-smoke.json"
  rm -f "$report" "$out/native-smoke.json"
fi
launched=$(xcrun simctl launch --terminate-running-process "$device" "$bundle")
pid=${launched##*: }
echo "launched $bundle on $device, pid $pid"

sleep "${IOS_LAUNCH_SECONDS:-40}"

xcrun simctl io "$device" screenshot "$out/launch.png" || true
xcrun simctl spawn "$device" log show --last 3m --style compact \
  --predicate 'process == "rocketvibe"' > "$out/app.log" 2>&1 || true

if ! kill -0 "$pid" 2>/dev/null; then
  find "$HOME/Library/Logs/DiagnosticReports" -name 'rocketvibe*' -mmin -10 -exec cp {} "$out/" \; 2>/dev/null || true
  tail -40 "$out/app.log" || true
  echo "$bundle died within ${IOS_LAUNCH_SECONDS:-40} s of its launch" >&2
  exit 1
fi
echo "$bundle still running after ${IOS_LAUNCH_SECONDS:-40} s: screenshot in $out/launch.png"

if [ "${IOS_NATIVE_SMOKE:-0}" = 1 ]; then
  cp "$report" "$out/native-smoke.json"
  node -e 'const result = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"));
    console.log(result);
    if (!result.passed) process.exit(1);' "$out/native-smoke.json"
fi
