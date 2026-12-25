#!/bin/sh
# Runs inside pkgforge-dev's Arch Linux image (see package-appimage.sh): builds
# the app against Arch's libraries, installs it under /usr, and lets
# quick-sharun gather it with every library it loads, glibc included, into an
# AppImage that needs nothing from the host.
#   scripts/appimage-build.sh <version> <out dir>
# The voice sidecar comes prebuilt (voice/scripts/build-linux.sh, glibc 2.35):
# $RV_VOICE, else dist/voice/rv-voice; without it the AppImage offers no voice,
# a failure when RV_VOICE_REQUIRED=1 (CI).
# RV_APP=gpui builds the GPUI app and its web helper instead of the GTK app.
set -eu
version=$1
out=$2
case ${RV_APP:-gtk} in
  gtk) app=rocket-vibe-gtk helpers='' libraries='gtk4 libadwaita' name="rocket-vibe-desktop-$version" ;;
  gpui) app=rocket-vibe-gpui helpers=rocket-vibe-web libraries='vulkan-icd-loader libxkbcommon-x11 fontconfig' name="rocket-vibe-desktop-gpui-$version" ;;
  *) echo "unknown app $RV_APP" >&2; exit 2 ;;
esac
cd "$(dirname "$0")/.."
voice=${RV_VOICE:-dist/voice/rv-voice}
if [ ! -f "$voice" ]; then
  if [ "${RV_VOICE_REQUIRED:-}" = 1 ]; then
    echo "no voice sidecar at $voice" >&2
    exit 1
  fi
  echo "warning: no voice sidecar at $voice, the AppImage will not offer voice" >&2
  voice=
fi

tools=294be3fc770c1418d13d6189e5ee779b81e1b578
base="https://raw.githubusercontent.com/pkgforge-dev/Anylinux-AppImages/$tools/useful-tools"
setup="https://raw.githubusercontent.com/pkgforge-dev/anylinux-setup-action/7278cbb7c3692fce7241d427614ef7984192f138/setup.sh"

curl -fsSL --retry 3 "$setup" -o /tmp/anylinux-setup.sh
QUICK_SHARUN="$base/quick-sharun.sh" DEBLOATED_PACKAGES="$base/get-debloated-pkgs.sh" \
  MAKE_AUR_PACKAGE="$base/make-aur-package.sh" sh /tmp/anylinux-setup.sh

# shellcheck disable=SC2086 # Package names.
pacman -S --needed --noconfirm \
  rust clang cmake pkgconf $libraries webkitgtk-6.0 \
  gstreamer gst-plugins-base gst-plugins-good gst-plugins-bad gst-libav
get-debloated-pkgs --add-mesa --prefer-nano icu-mini libxml2-mini opus-mini

programs=
for program in $app $helpers; do
  CARGO_TARGET_DIR=target/appimage cargo build --release --locked -p "$program"
  install -Dm755 "target/appimage/release/$program" "/usr/bin/$program"
  programs="$programs /usr/bin/$program"
done
# Wrapped by sharun like the app, so it runs on the bundled glibc and finds the
# bundled PulseAudio that libwebrtc opens: AppDir/bin/rv-voice, which the app
# finds under $SHARUN_DIR (rv-core/src/voice.rs). Beside it rv-screen-audio,
# the screen's sound through PipeWire, which rv-voice finds the same way.
sidecar=
if [ -n "$voice" ]; then
  install -Dm755 "$voice" /usr/bin/rv-voice
  sidecar=/usr/bin/rv-voice
  helper="$(dirname "$voice")/rv-screen-audio"
  if [ -f "$helper" ]; then
    install -Dm755 "$helper" /usr/bin/rv-screen-audio
    sidecar="$sidecar /usr/bin/rv-screen-audio"
  fi
fi
install -d /usr/share/applications
sed "s/^Exec=rocket-vibe-gtk /Exec=$app /" data/com.rocketvibe.app.desktop > /usr/share/applications/com.rocketvibe.app.desktop
for size in data/icons/hicolor/*; do
  install -Dm644 "$size/apps/com.rocketvibe.app.png" "/usr/share/icons/hicolor/${size##*/}/apps/com.rocketvibe.app.png"
done

export ARCH=x86_64 VERSION="$version" OUTPATH=/tmp/appimage-out CI=1
export DESKTOP=/usr/share/applications/com.rocketvibe.app.desktop
export ICON=/usr/share/icons/hicolor/256x256/apps/com.rocketvibe.app.png
export STARTUPWMCLASS=com.rocketvibe.app GTK_CLASS_FIX=1
export DEPLOY_GSTREAMER=1 DEPLOY_GTK=1 DEPLOY_PULSE=1 DEPLOY_PIPEWIRE=1
if [ "$app" = rocket-vibe-gpui ]; then export DEPLOY_VULKAN=1 DEPLOY_OPENGL=1; fi
export UPINFO=none
rm -rf AppDir /tmp/appimage-out
# shellcheck disable=SC2086 # Paths without spaces.
quick-sharun $programs $sidecar /usr/share/icons/Adwaita
bash scripts/fetch-dictionaries.sh AppDir/share/hunspell
bash scripts/fetch-emoji-font.sh AppDir/share/fonts
quick-sharun --make-appimage

mkdir -p "$out"
set -- /tmp/appimage-out/*.AppImage
mv "$1" "$out/$name-linux-x86_64.AppImage"
rm -rf AppDir
echo "$out/$name-linux-x86_64.AppImage"
