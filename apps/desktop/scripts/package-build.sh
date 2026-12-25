#!/bin/sh
# Runs inside the distribution a package is for: builds the app against its
# libraries and packages it with the prebuilt sidecars of dist/voice (see
# package-linux.sh).
#   scripts/package-build.sh <version> <deb|rpm|archlinux> <out dir>
# The GTK app needs libadwaita 1.6, which Debian 13 has and Ubuntu 24.04 lacks.
# RV_APP=gpui builds the GPUI app and its web helper, down to Ubuntu 24.04.
set -eu
version=$1
packager=$2
out=$3
case ${RV_APP:-gtk} in
  gtk) programs=rocket-vibe-gtk ;;
  gpui) programs='rocket-vibe-gpui rocket-vibe-web' ;;
  *) echo "unknown app $RV_APP" >&2; exit 2 ;;
esac
cd "$(dirname "$0")/.."
case $packager in
  deb)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    set -- ca-certificates curl git build-essential cmake clang pkg-config \
      libgtk-4-dev libwebkitgtk-6.0-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev
    if [ "${RV_APP:-gtk}" = gtk ]; then
      set -- "$@" libadwaita-1-dev
    else
      set -- "$@" libxkbcommon-x11-dev libxcb1-dev libfreetype-dev libfontconfig-dev
    fi
    apt-get install -y -qq --no-install-recommends "$@" >/dev/null
    ;;
  rpm)
    set -- curl git gcc gcc-c++ cmake clang pkgconf-pkg-config \
      gtk4-devel webkitgtk6.0-devel gstreamer1-devel gstreamer1-plugins-base-devel
    if [ "${RV_APP:-gtk}" = gtk ]; then
      set -- "$@" libadwaita-devel
    else
      set -- "$@" libxkbcommon-x11-devel libxcb-devel freetype-devel fontconfig-devel
    fi
    dnf install -y -q --setopt=install_weak_deps=False "$@" >/dev/null
    ;;
  archlinux)
    set -- git base-devel rust clang cmake gtk4 webkitgtk-6.0 gstreamer gst-plugins-base
    if [ "${RV_APP:-gtk}" = gtk ]; then
      set -- "$@" libadwaita
    else
      set -- "$@" libxkbcommon-x11 fontconfig
    fi
    pacman -Syu --needed --noconfirm "$@" >/dev/null
    ;;
  *) echo "unknown packager $packager" >&2; exit 2 ;;
esac
if ! command -v cargo >/dev/null; then
  curl -fsSL --retry 3 https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null
  PATH="$HOME/.cargo/bin:$PATH"
fi
export CARGO_TARGET_DIR="target/$packager"
for program in $programs; do
  cargo build --release --locked -p "$program"
done
RV_BINARIES="$CARGO_TARGET_DIR/release" sh scripts/package-linux.sh "$version" "$packager" "$out"
