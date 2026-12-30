#!/usr/bin/env bash
# Archives ios/ (prebuilt with RV_IOS_STORE_BUILD) for iPhones and uploads it to
# TestFlight, for internal testers only.
#
#   scripts/ios-testflight.sh <output directory> <exportOptions.plist>
#
# API_KEY_FILE, API_KEY_ID and API_ISSUER_ID name the App Store Connect key.
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:?usage: ios-testflight.sh <output directory> <exportOptions.plist>}
options=${2:?usage: ios-testflight.sh <output directory> <exportOptions.plist>}
mkdir -p "$out"

run() {
  local log=$1 status=0
  shift
  xcodebuild "$@" > "$log" 2>&1 || status=$?
  if [ "$status" -ne 0 ]; then
    grep -E -B2 -A6 '(error:|fatal error:|Undefined symbols|\*\* [A-Z]+ FAILED \*\*)' "$log" | tail -150 || tail -60 "$log"
    echo "xcodebuild failed ($status): full log in $log" >&2
    exit "$status"
  fi
}

archive="$out/RocketVibe.xcarchive"
run "$out/archive.log" \
  -workspace ios/RocketVibe.xcworkspace \
  -scheme RocketVibe \
  -configuration Release \
  -sdk iphoneos \
  -destination 'generic/platform=iOS' \
  -derivedDataPath "$out/derived" \
  -archivePath "$archive" \
  archive

app="$archive/Products/Applications/RocketVibe.app"
for extension in NotificationService ShareExtension ScreenBroadcast; do
  [ -d "$app/PlugIns/$extension.appex" ] || { echo "$app does not embed $extension" >&2; exit 1; }
done
codesign --verify --deep --strict "$app"
codesign --display --entitlements - --xml "$app" 2>/dev/null | plutil -convert xml1 -o "$out/entitlements.plist" -
[ "$(/usr/libexec/PlistBuddy -c 'Print :aps-environment' "$out/entitlements.plist")" = production ] \
  || { echo "the app is not signed for production push" >&2; exit 1; }

run "$out/upload.log" \
  -exportArchive \
  -archivePath "$archive" \
  -exportPath "$out/export" \
  -exportOptionsPlist "$options" \
  -authenticationKeyPath "$API_KEY_FILE" \
  -authenticationKeyID "$API_KEY_ID" \
  -authenticationKeyIssuerID "$API_ISSUER_ID"
echo "uploaded build $(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$app/Info.plist")"
