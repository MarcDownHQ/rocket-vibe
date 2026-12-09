#!/bin/sh
# Runs inside debian:13: builds the app against Debian's libraries (libadwaita
# 1.6 or later, which Ubuntu 24.04 lacks) and packages it as a .deb with the
# prebuilt sidecars of dist/voice (see package-linux.sh).
#   scripts/deb-build.sh <version> <out dir>
set -eu
version=$1
out=$2
cd "$(dirname "$0")/.."
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
  ca-certificates curl git build-essential cmake clang pkg-config \
  libgtk-4-dev libadwaita-1-dev libwebkitgtk-6.0-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev >/dev/null
if ! command -v cargo >/dev/null; then
  curl -fsSL --retry 3 https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null
  PATH="$HOME/.cargo/bin:$PATH"
fi
CARGO_TARGET_DIR=target/debian cargo build --release --locked -p rocket-vibe-gtk
RV_BINARY=target/debian/release/rocket-vibe-gtk sh scripts/package-linux.sh "$version" deb "$out"
