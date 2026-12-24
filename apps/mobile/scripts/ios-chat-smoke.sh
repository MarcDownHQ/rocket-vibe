#!/usr/bin/env bash
# Runs the chat test entry point in a new disposable simulator. See docs/DEV.md.
set -euo pipefail
umask 077

app=${1:?usage: ios-chat-smoke.sh <test .app> <output directory> < fixtures.json}
out=${2:?provide an output directory}
test -d "$app" || { echo "Missing test app: $app" >&2; exit 1; }
mkdir -p "$out"
report="$out/chat-results.json"
rm -f "$report"
simctl=(xcrun simctl)
if [[ -n ${SIMCTL:-} ]]; then simctl=("$SIMCTL"); fi
# Keep stdin for the test fixture, including when piped over SSH.
exec 3<&0 </dev/null
device=$("${simctl[@]}" create 'RocketVibe chat tests' com.apple.CoreSimulator.SimDeviceType.iPhone-17 ${IOS_RUNTIME:+"$IOS_RUNTIME"})
trap '"${simctl[@]}" shutdown "$device" >/dev/null 2>&1 || true; "${simctl[@]}" delete "$device"' EXIT
"${simctl[@]}" bootstatus "$device" -b > "$out/boot.log"
"${simctl[@]}" install "$device" "$app"
bundle=dev.marcdown.rocketvibe
dir=$("${simctl[@]}" get_app_container "$device" "$bundle" data)/Documents
# Derive the short-lived code after boot. Only the code reaches the simulator.
node --input-type=module -e '
  import { readFileSync } from "node:fs";
  import { pathToFileURL } from "node:url";
  let config;
  try { config = JSON.parse(readFileSync(0, "utf8")); }
  catch { throw new Error("Expected JSON test credentials on stdin"); }
  if (config.totpSecret) {
    const { totp } = await import(pathToFileURL(process.argv[1]));
    config.totp = totp(config.totpSecret, Date.now() + 30000);
    delete config.totpSecret;
  }
  process.stdout.write(JSON.stringify(config));
' "$(dirname "$0")/../e2e/harness/totp.mjs" <&3 > "$dir/chat-fixture.json"
exec 3<&-
"${simctl[@]}" launch "$device" "$bundle"
for ((i=0; i<150; i++)); do
  if [[ -s "$dir/chat-results.json" ]]; then
    cp "$dir/chat-results.json" "$report"
    node -e '
      const result = JSON.parse(require("node:fs").readFileSync(process.argv[1], "utf8"));
      console.log(result);
      if (!result.passed || !result.checks.length) process.exit(1);
    ' "$report"
    exit 0
  fi
  sleep 1
done
echo 'No chat result in 150 seconds. Check ENTRY_FILE and server connectivity.' >&2
exit 1
