#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
network=none
case "${1:-}" in
    --host-network) network=host; shift ;;
esac
if (( $# )); then echo 'Usage: mcp-ui.sh [--host-network]' >&2; exit 2; fi
if [[ ${RV_APP:-gtk} == gpui ]]; then
    binary=${RV_BIN:-"$PWD/target/debug/rocket-vibe-gpui"}
    if [[ ! -x "$binary" ]]; then echo 'Build rocket-vibe-gpui with apps/desktop/scripts/build.sh first.' >&2; exit 1; fi
    docker build -q -t rocket-vibe-ui-checks -f docker/Dockerfile.ui docker >/dev/null
    exec docker run --rm --init -i --network "$network" --cap-add IPC_LOCK -v "$binary:/app:ro" -v "$PWD/tests/ui:/repo/apps/desktop/tests/ui:ro" \
        -e RV_BIN=/app -e PYTHONDONTWRITEBYTECODE=1 rocket-vibe-ui-checks python3 /repo/apps/desktop/tests/ui/run.py --serve
fi
target=${RV_BUILD_TARGET_DIR:-"$PWD/target"}
binary="$target/debug/rocket-vibe-gtk"
if [[ ! -x "$binary" ]]; then echo 'Run apps/desktop/scripts/build.sh first.' >&2; exit 1; fi
exec docker run --rm --init -i --network "$network" --cap-add IPC_LOCK -v "$binary:/app:ro" \
    -e HOME=/tmp/user -e LANG=C.UTF-8 -e GDK_BACKEND=x11 -e GSK_RENDERER=cairo \
    -e GTK_A11Y=none -e RV_MCP_UI=1 rocket-vibe-rs-build dbus-run-session -- bash -ec '
    mkdir -p "$HOME/.config/rocket-vibe-rs"
    touch "$HOME/.config/rocket-vibe-rs/no-update-check"
    printf "\n" | gnome-keyring-daemon --unlock --components=secrets >/dev/null
    read -r display < <(Xvfb -displayfd 1 -screen 0 1280x900x24 -nolisten tcp </dev/null)
    export DISPLAY=":$display"
    exec /app
'
