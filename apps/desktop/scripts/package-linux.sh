#!/bin/sh
# Builds the .deb, .rpm or Arch package (packaging/nfpm.yaml) from a release
# build of the app and the prebuilt sidecars, on the distribution it targets:
#   scripts/package-linux.sh <version> <deb|rpm|archlinux> <out dir>
# The app comes from $RV_BINARIES, else target/release, the sidecars rv-voice and
# rv-screen-audio from $RV_VOICE_DIR, else dist/voice. nfpm is taken from PATH,
# else downloaded and checked against its pinned digest. RV_APP=gpui packages
# the GPUI app and its web helper instead of the GTK app.
set -eu
version=$1
packager=$2
out=$3
cd "$(dirname "$0")/.."
case ${RV_APP:-gtk} in
  gtk) app=rocket-vibe-gtk helpers='' file="rocket-vibe-desktop-$version-linux-x86_64" ;;
  gpui) app=rocket-vibe-gpui helpers=rocket-vibe-web file="rocket-vibe-desktop-gpui-$version-linux-x86_64" ;;
  *) echo "unknown app $RV_APP" >&2; exit 2 ;;
esac
binaries=${RV_BINARIES:-target/release}
voice=${RV_VOICE_DIR:-dist/voice}
notice=${RV_WHATSAPP_LICENSES:-dist/whatsapp/rv-whatsapp-licenses-linux.txt}

case $packager in
  deb) name="$file.deb" ;;
  rpm) name="$file.rpm" ;;
  archlinux) name="$file.pkg.tar.zst" ;;
  *) echo "unknown packager $packager" >&2; exit 2 ;;
esac

nfpm=nfpm
if ! nfpm --version >/dev/null 2>&1; then
  release=2.49.0
  digest=2afaa5ffb5e3493402e31e7c67a5a1fb42133e3f66fc315ca0051934125561c7
  tools=$(mktemp -d)
  curl -fsSL --retry 3 -o "$tools/nfpm.tar.gz" \
    "https://github.com/goreleaser/nfpm/releases/download/v$release/nfpm_${release}_Linux_x86_64.tar.gz"
  echo "$digest  $tools/nfpm.tar.gz" | sha256sum -c - >/dev/null
  tar -xzf "$tools/nfpm.tar.gz" -C "$tools" nfpm
  nfpm=$tools/nfpm
fi

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
for program in $app $helpers; do
  install -Dm755 "$binaries/$program" "$stage/bin/$program"
done
install -Dm755 "$voice/rv-voice" "$stage/bin/rv-voice"
install -Dm755 "$voice/rv-screen-audio" "$stage/bin/rv-screen-audio"
mkdir -p "$stage/share/applications" "$stage/share/dbus-1/services"
sed "s|^Exec=rocket-vibe-gtk |Exec=$app |" data/com.rocketvibe.app.desktop \
  > "$stage/share/applications/com.rocketvibe.app.desktop"
sed "s|^Exec=rocket-vibe-gtk |Exec=/usr/bin/$app |" data/com.rocketvibe.app.service \
  > "$stage/share/dbus-1/services/com.rocketvibe.app.service"
for size in data/icons/hicolor/*; do
  install -Dm644 "$size/apps/com.rocketvibe.app.png" "$stage/share/icons/hicolor/${size##*/}/apps/com.rocketvibe.app.png"
done
install -Dm644 README.md "$stage/share/doc/README.md"
install -Dm644 CHANGELOG.md "$stage/share/doc/CHANGELOG.md"
install -Dm644 "$notice" "$stage/share/doc/rv-whatsapp-licenses.txt"

mkdir -p "$out"
target=$(cd "$out" && pwd)/$name
cat packaging/nfpm.yaml "packaging/depends-${app#rocket-vibe-}.yaml" > "$stage/nfpm.yaml"
epoch=$(git -c safe.directory='*' log -1 --format=%ct 2>/dev/null || date +%s)
(cd "$stage" && VERSION=$version SOURCE_DATE_EPOCH=$epoch "$nfpm" package -f nfpm.yaml -p "$packager" -t "$target" >/dev/null)
echo "$target"
