#!/usr/bin/env bash
# Drives the built desktop app through tests/ui, against a new Vibez server:
#   scripts/ui-checks.sh [-j N] [CHECK...]
# RV_BIN is the app as the container sees it (/workspace is the repository),
# VIBEZ_IMAGE the server, else the last one released.
set -euo pipefail
cd "$(dirname "$0")/../../.."
if [[ $(docker info -f '{{.SecurityOptions}}' 2>/dev/null || true) != *rootless* ]]; then
  RV_UI_USER="$(id -u):$(id -g)"
  export RV_UI_USER
fi
RV_UI_PASSWORD=$(od -An -N12 -tx1 /dev/urandom | tr -d " \n")
export RV_UI_PASSWORD
compose() { docker compose -f docker/compose.ui-checks.yml "$@"; }
trap 'compose down -v --timeout 1 >/dev/null 2>&1' EXIT

mkdir -p artifacts/ui
compose build -q app
compose up -d server
for _ in $(seq 60); do
  compose exec -T server vibez health >/dev/null 2>&1 && break
  sleep 1
done
compose exec -T server vibez create-user administrator >/dev/null
id=$(compose exec -T server vibez list-users | grep -oE '"id":"[0-9a-f]+"' | cut -d'"' -f4)
compose exec -T server vibez set-user "$id" --admin true >/dev/null
compose run --rm app python3 tests/ui/run.py "$@"
