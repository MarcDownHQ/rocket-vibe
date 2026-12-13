#!/usr/bin/env bash
# Run the supplied iOS test command against a fresh Mattermost instance.
# The command can be local or ssh with a loopback reverse forward (docs/DEV.md).
set -euo pipefail
if (( $# == 0 )); then echo 'usage: ios-mattermost.sh <test command> [args...]' >&2; exit 1; fi
root=$(cd "$(dirname "$0")/../../.." && pwd)
export MM_URL=http://127.0.0.1:18065
# Use the same image as the development bench, with a disposable database.
container=$(docker run --rm -d -p 127.0.0.1:18065:8065 mattermost/mattermost-preview:11.11.1)
trap 'docker rm -f "$container" >/dev/null' EXIT
for ((i=0; i<120; i++)); do
  if curl -fs --max-time 2 "$MM_URL/api/v4/system/ping" >/dev/null; then break; fi
  sleep 1
done
curl -fsS --max-time 5 "$MM_URL/api/v4/system/ping" >/dev/null
password="Aa1!$(openssl rand -hex 18)"
MM_PASSWORD="$password" node "$root/scripts/seed-mattermost.mjs" >/dev/null
printf '{"mattermost":"%s"}' "$password" | "$@"
