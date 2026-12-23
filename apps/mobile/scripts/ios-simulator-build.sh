#!/usr/bin/env bash
# Compiles ios/ (from `npx expo prebuild --platform ios`) for the simulator, in
# Release so the JavaScript bundle is embedded and no Metro is needed.
#
#   scripts/ios-simulator-build.sh <output directory>
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:?usage: ios-simulator-build.sh <output directory>}
mkdir -p "$out"
log="$out/xcodebuild.log"

status=0
# React Native points CC at its ccache wrapper through REACT_NATIVE_PATH, which
# is derived from PODS_ROOT: a target without pods (ShareExtension) has none.
xcodebuild \
  -workspace ios/rocketvibe.xcworkspace \
  -scheme rocketvibe \
  -configuration Release \
  -sdk iphonesimulator \
  -destination 'generic/platform=iOS Simulator' \
  -derivedDataPath "$out/derived" \
  REACT_NATIVE_PATH="$PWD/node_modules/react-native" \
  ARCHS="$(uname -m)" ONLY_ACTIVE_ARCH=NO ENTRY_FILE="${ENTRY_FILE:-}" \
  build > "$log" 2>&1 || status=$?

if [ "$status" -ne 0 ]; then
  grep -E -B2 -A6 '(error:|fatal error:|Undefined symbols|\*\* BUILD FAILED \*\*)' "$log" | tail -150 || tail -60 "$log"
  echo "xcodebuild failed ($status): full log in $log" >&2
  exit "$status"
fi

app="$out/derived/Build/Products/Release-iphonesimulator/rocketvibe.app"
[ -d "$app" ] || { echo "xcodebuild succeeded but $app is missing" >&2; exit 1; }
echo "built $app ($(du -sh "$app" | cut -f1))"
