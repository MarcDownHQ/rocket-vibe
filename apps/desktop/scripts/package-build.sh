#!/bin/sh
# Runs inside the distribution a package is for: builds the app against its
# libraries and packages it with the prebuilt sidecars of dist/voice (see
# package-linux.sh).
#   scripts/package-build.sh <version> <deb|rpm|archlinux> <out dir>
# Ubuntu 24.04 is the oldest one whose libraries are recent enough.
set -eu
version=$1
packager=$2
out=$3
cd "$(dirname "$0")/.."
case $packager in
  deb)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    set -- ca-certificates curl git build-essential cmake clang pkg-config \
      libgtk-4-dev libwebkitgtk-6.0-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
      libxkbcommon-x11-dev libxcb1-dev libfreetype-dev libfontconfig-dev
    apt-get install -y -qq --no-install-recommends "$@" >/dev/null
    ;;
  rpm)
    set -- curl git gcc gcc-c++ cmake clang pkgconf-pkg-config \
      gtk4-devel webkitgtk6.0-devel gstreamer1-devel gstreamer1-plugins-base-devel \
      libxkbcommon-x11-devel libxcb-devel freetype-devel fontconfig-devel
    dnf install -y -q --setopt=install_weak_deps=False "$@" >/dev/null
    ;;
  archlinux)
    set -- git base-devel rust clang cmake gtk4 webkitgtk-6.0 gstreamer gst-plugins-base \
      libxkbcommon-x11 fontconfig
    pacman -Syu --needed --noconfirm "$@" >/dev/null
    ;;
  *) echo "unknown packager $packager" >&2; exit 2 ;;
esac
if ! command -v cargo >/dev/null; then
  curl -fsSL --retry 3 https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null
  PATH="$HOME/.cargo/bin:$PATH"
fi
export CARGO_TARGET_DIR="target/$packager"
cargo build --release --locked -p rocket-vibe-gpui -p rocket-vibe-web
RV_BINARIES="$CARGO_TARGET_DIR/release" sh scripts/package-linux.sh "$version" "$packager" "$out"
