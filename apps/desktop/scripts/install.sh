#!/bin/sh
# Installs the latest rocket-vibe desktop release for this user, no root
# needed: the AppImage in ~/.local/bin, a launcher entry and icons, and the
# rocketvibe:// links. Run it again to update; --uninstall removes it all but
# your accounts and messages. The AppImage is installed only when its release
# signature (minisign, checked with minisign or OpenSSL 3) verifies.
#   curl -fsSL https://raw.githubusercontent.com/MarcDownHQ/rocket-vibe/master/apps/desktop/scripts/install.sh | sh
#   curl -fsSL …/install.sh | sh -s -- --uninstall
#   curl -fsSL …/install.sh | sh -s -- --insecure-skip-verify
set -eu

repo=MarcDownHQ/rocket-vibe
releases=${ROCKET_VIBE_RELEASES:-https://api.github.com/repos/$repo/releases?per_page=100}
app_id=com.rocketvibe.app
bin_dir=${XDG_BIN_HOME:-$HOME/.local/bin}
data_dir=${XDG_DATA_HOME:-$HOME/.local/share}
appimage=$bin_dir/rocket-vibe.AppImage
desktop=$data_dir/applications/$app_id.desktop
service=$data_dir/dbus-1/services/$app_id.service
icons=$data_dir/icons/hicolor
sizes="32x32 48x48 64x64 128x128 256x256 512x512"
release_key=RWQrEOxQxVrmjZdW60GkMwVNoY5bIokR3IIfloTzR0fDUOe3kKRELbLB
skip_verify=

say() { printf '%s\n' "$*"; }
fail() { printf 'rocket-vibe: %s\n' "$*" >&2; exit 1; }

fetch() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --retry 3 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -q -O "$2" "$1"
  else
    fail "curl or wget is needed"
  fi
}

bytes() {
  dd if="$1" bs=1 skip="$2" count="$3" 2>/dev/null
}

hex() {
  od -An -tx1 | tr -d ' \n'
}

openssl_verify() {
  printf '\060\052\060\005\006\003\053\145\160\003\041\000' > "$4.der"
  bytes "$1" 10 32 >> "$4.der"
  openssl pkeyutl -verify -pubin -keyform DER -inkey "$4.der" -rawin -in "$2" -sigfile "$3" >/dev/null 2>&1
}

verify_with_openssl() {
  file=$1 sig=$2 v=$work/verify
  mkdir -p "$v"
  printf '%s' "$release_key" | openssl base64 -d -A > "$v/key" 2>/dev/null || return 1
  sed -n 2p "$sig" | tr -d '\r\n' | openssl base64 -d -A > "$v/sig" 2>/dev/null || return 1
  sed -n 4p "$sig" | tr -d '\r\n' | openssl base64 -d -A > "$v/global" 2>/dev/null || return 1
  comment=$(sed -n 3p "$sig" | tr -d '\r')
  case $comment in
    "trusted comment: "*) comment=${comment#trusted comment: } ;;
    *) return 1 ;;
  esac
  [ "$(wc -c < "$v/key")" -eq 42 ] && [ "$(wc -c < "$v/sig")" -eq 74 ] && [ "$(wc -c < "$v/global")" -eq 64 ] || return 1
  [ "$(bytes "$v/key" 0 2)" = Ed ] && [ "$(bytes "$v/sig" 0 2)" = ED ] || return 1
  [ "$(bytes "$v/key" 2 8 | hex)" = "$(bytes "$v/sig" 2 8 | hex)" ] || return 1
  bytes "$v/sig" 10 64 > "$v/signature"
  openssl dgst -blake2b512 -binary "$file" > "$v/digest" || return 1
  openssl_verify "$v/key" "$v/digest" "$v/signature" "$v/pub" || return 1
  { cat "$v/signature"; printf '%s' "$comment"; } > "$v/signed-comment"
  openssl_verify "$v/key" "$v/signed-comment" "$v/global" "$v/pub"
}

has_openssl3() {
  command -v openssl >/dev/null 2>&1 \
    && openssl version 2>/dev/null | grep -q '^OpenSSL [3-9]' \
    && openssl dgst -blake2b512 -binary /dev/null >/dev/null 2>&1
}

verify() {
  case $(sed -n 2p "$2") in
    RU*) ;;
    *) fail "the release signature is not a prehashed minisign signature: refusing to install" ;;
  esac
  if command -v minisign >/dev/null 2>&1; then
    minisign -V -q -P "$release_key" -m "$1" -x "$2" >/dev/null 2>&1 \
      || fail "the download does not match its release signature: refusing to install"
  elif has_openssl3; then
    verify_with_openssl "$1" "$2" \
      || fail "the download does not match its release signature: refusing to install"
  else
    fail "cannot check the download's signature: install minisign (apt install minisign, dnf install minisign, pacman -S minisign, or https://jedisct1.github.io/minisign/) or OpenSSL 3, then run this again; --insecure-skip-verify installs without checking"
  fi
}

refresh_caches() {
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "$data_dir/applications" 2>/dev/null || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t "$icons" 2>/dev/null || true
  fi
}

uninstall() {
  rm -f "$appimage" "$desktop" "$service"
  for size in $sizes; do
    rm -f "$icons/$size/apps/$app_id.png"
  done
  refresh_caches
  say "rocket-vibe is uninstalled."
  say "Your accounts and messages stay in ${XDG_CONFIG_HOME:-$HOME/.config}/rocket-vibe-rs and $data_dir/rocket-vibe-rs; delete them to remove everything."
}

install() {
  [ "$(uname -s)" = Linux ] || fail "this installs the Linux app; see https://github.com/$repo/releases for the others"
  [ "$(uname -m)" = x86_64 ] || fail "only x86_64 is built for now"

  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT INT TERM

  say "Looking for the latest release..."
  fetch "$releases" "$work/releases.json" \
    || fail "cannot reach GitHub"
  url=$(grep -o '"browser_download_url": *"[^"]*/download/desktop-v[0-9]*\.[0-9]*\.[0-9]*/[^"]*-linux-x86_64\.AppImage"' "$work/releases.json" \
    | sed 's/.*"\(http[^"]*\)"$/\1/' \
    | head -n 1)
  [ -n "$url" ] || fail "no desktop release with an AppImage found"
  tag=$(printf '%s\n' "$url" | sed 's|.*/download/\([^/]*\)/.*|\1|')
  version=${tag#desktop-v}

  say "Installing rocket-vibe $version..."
  mkdir -p "$bin_dir" "$data_dir/applications"
  fetch "$url" "$work/rocket-vibe.AppImage" || fail "download failed: $url"
  if [ -n "$skip_verify" ]; then
    say "Warning: --insecure-skip-verify given, the download's signature is not checked."
  else
    fetch "$url.minisig" "$work/rocket-vibe.AppImage.minisig" \
      || fail "no release signature at $url.minisig: refusing to install"
    verify "$work/rocket-vibe.AppImage" "$work/rocket-vibe.AppImage.minisig"
    say "Signature verified."
  fi
  chmod 755 "$work/rocket-vibe.AppImage"
  mv -f "$work/rocket-vibe.AppImage" "$appimage"

  raw="https://raw.githubusercontent.com/$repo/$tag/apps/desktop/data"
  fetch "$raw/$app_id.desktop" "$work/entry.desktop" || fail "cannot fetch the launcher entry"
  sed -e "s|^Exec=.*|Exec=\"$appimage\" %u|" -e "/^TryExec=/d" "$work/entry.desktop" > "$desktop"
  mkdir -p "$data_dir/dbus-1/services"
  printf '[D-BUS Service]\nName=%s\nExec="%s" --gapplication-service\n' "$app_id" "$appimage" > "$service"
  for size in $sizes; do
    mkdir -p "$icons/$size/apps"
    fetch "$raw/icons/hicolor/$size/apps/$app_id.png" "$icons/$size/apps/$app_id.png" || true
  done
  if command -v xdg-mime >/dev/null 2>&1; then
    xdg-mime default "$app_id.desktop" x-scheme-handler/rocketvibe 2>/dev/null || true
  fi
  refresh_caches

  say "rocket-vibe $version is installed: $appimage"
  say "Start it from your applications menu. It updates itself from then on; running this again works too."
  case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *) say "($bin_dir is not in your PATH: the menu entry works regardless.)" ;;
  esac
}

action=install
for arg in "$@"; do
  case $arg in
    --uninstall) action=uninstall ;;
    --insecure-skip-verify) skip_verify=1 ;;
    *) fail "usage: install.sh [--uninstall | --insecure-skip-verify]" ;;
  esac
done
$action
