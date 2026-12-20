#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
target=${RV_BUILD_TARGET_DIR:-"$PWD/target"}
docker run --rm --cap-add IPC_LOCK --network none -v "$target/debug:/bin-under-test:ro" -v "$PWD/tests:/tests:ro" \
  -e HOME=/tmp/user rocket-vibe-rs-build dbus-run-session -- bash -ec '
    mkdir -p "$HOME"
    printf "\n" | gnome-keyring-daemon --unlock --components=secrets >/dev/null
    exec timeout 60 python3 /tests/mcp.py
  '
