#!/usr/bin/env bash
# After a release build, on macOS with Homebrew's gtk4, libadwaita,
# gstreamer and dylibbundler: RocketVibe.app, which runs without Homebrew,
# in a DMG. Signed with MACOS_SIGN_IDENTITY (a Developer ID Application
# identity in the keychain, hardened runtime) when set, ad-hoc otherwise.
#   scripts/package-macos.sh <version>
# The voice sidecar comes prebuilt (voice/README.md): $RV_VOICE, else
# dist/voice/rv-voice, put in Contents/MacOS next to the app and signed like it;
# without it the app offers no voice, a failure when RV_VOICE_REQUIRED=1 (CI).
# RV_APP=gpui packages the GPUI app, which needs neither GTK's schemas, icons
# and image loaders nor fontconfig, instead of the GTK one.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$1
app_kind=${RV_APP:-gtk}
exe=rocket-vibe-$app_kind
voice=${RV_VOICE:-dist/voice/rv-voice}
if [ ! -f "$voice" ]; then
  if [ "${RV_VOICE_REQUIRED:-}" = 1 ]; then
    echo "no voice sidecar at $voice" >&2
    exit 1
  fi
  echo "warning: no voice sidecar at $voice, the bundle will not offer voice" >&2
  voice=
fi
# The licences of the crates the WhatsApp engine links into the app
# (desktop-whatsapp.yml), when given.
notice=${RV_WHATSAPP_LICENSES:-dist/whatsapp/rv-whatsapp-licenses-macos.txt}
brew=$(brew --prefix)
app=dist/RocketVibe.app
contents=$app/Contents
res=$contents/Resources
rm -rf "$app" dist/dmg
mkdir -p "$contents/MacOS" "$contents/Frameworks" "$res/lib/gstreamer-1.0" "$res/share"

sed "s/@VERSION@/$version/g; s/rocket-vibe-gtk/$exe/" data/macos/Info.plist > "$contents/Info.plist"
cp "target/release/$exe" "$contents/MacOS/"
# System frameworks only (no Homebrew): artifacts lose the executable bit.
if [ -n "$voice" ]; then install -m 755 "$voice" "$contents/MacOS/rv-voice"; fi
if [ -f "$notice" ]; then cp "$notice" "$res/rv-whatsapp-licenses.txt"; fi
scanner="$brew/libexec/gstreamer-1.0/gst-plugin-scanner"
if [ -f "$scanner" ]; then cp "$scanner" "$contents/MacOS/"; fi

# The app plays through playbin and an appsink.
for plugin in coreelements audioconvert audioresample autodetect osxaudio opus vorbis ogg playback app \
  typefindfunctions audioparsers isomp4 matroska videoconvertscale volume applemedia; do
  cp "$brew/lib/gstreamer-1.0/libgst$plugin.dylib" "$res/lib/gstreamer-1.0/"
done
if [ "$app_kind" = gtk ]; then
  cp -RL "$brew/lib/gdk-pixbuf-2.0" "$res/lib/"
  if [ -d "$brew/lib/gtk-4.0" ]; then cp -RL "$brew/lib/gtk-4.0" "$res/lib/"; fi

  mkdir -p "$res/etc" "$res/share/glib-2.0/schemas" "$res/share/icons"
  cp -RL "$brew/etc/fonts" "$res/etc/"
  cp "$brew"/share/glib-2.0/schemas/*.xml "$res/share/glib-2.0/schemas/"
  glib-compile-schemas "$res/share/glib-2.0/schemas"
  cp -RL "$brew/share/icons/Adwaita" "$brew/share/icons/hicolor" "$res/share/icons/"
  scripts/fetch-emoji-font.sh "$res/share/fonts"
fi
scripts/fetch-dictionaries.sh "$res/share/hunspell"

iconset=dist/rocket-vibe.iconset
rm -rf "$iconset" && mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z $size $size ../mobile/assets/icon.png --out "$iconset/icon_${size}x${size}.png" > /dev/null
  sips -z $((size * 2)) $((size * 2)) ../mobile/assets/icon.png --out "$iconset/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns "$iconset" -o "$res/rocket-vibe.icns"
test -f "$res/$(plutil -extract CFBundleIconFile raw "$contents/Info.plist").icns"
rm -rf "$iconset"

# Every Mach-O the bundle carries, and the Homebrew libraries they need,
# copied into Frameworks with their paths rewritten.
machos() {
  find "$contents" -type f \( -perm -u+x -o -name '*.dylib' -o -name '*.so' \) -print0 |
    xargs -0 file | awk -F: '/Mach-O/ {print $1}'
}
args=()
while IFS= read -r file; do args+=(-x "$file"); done < <(machos)
if ! dylibbundler -of -b -cd -d "$contents/Frameworks" -p @executable_path/../Frameworks/ -s "$brew/lib" "${args[@]}" \
  > dist/dylibbundler.log 2>&1; then
  cat dist/dylibbundler.log >&2
  exit 1
fi
# Plugins and loaders are opened by path: their own install name still reads
# Homebrew's, which the check below would rightly refuse.
find "$res" -type f \( -name '*.dylib' -o -name '*.so' \) -print0 | while IFS= read -r -d '' file; do
  install_name_tool -id "@loader_path/$(basename "$file")" "$file" 2> /dev/null
done

leftovers=$(machos | while IFS= read -r file; do otool -L "$file" | awk -v f="$file" 'NR > 1 && $1 ~ /^\/(opt|usr\/local)\// {print f ": " $1}'; done)
if [ -n "$leftovers" ]; then
  echo "still pointing into Homebrew:" >&2
  echo "$leftovers" >&2
  exit 1
fi

# Rewriting a library breaks its signature, and Apple Silicon runs nothing
# unsigned. Libraries first, the programs (with their entitlements) last.
identity=${MACOS_SIGN_IDENTITY:--}
sign=(codesign --force --sign "$identity")
if [ "$identity" != - ]; then sign+=(--options runtime --timestamp); fi
machos | grep -v "^$contents/MacOS/" | while IFS= read -r file; do "${sign[@]}" "$file"; done
# rv-voice opens the microphone: the same entitlements (audio input) as the app.
for program in "$contents/MacOS/gst-plugin-scanner" "$contents/MacOS/rv-voice" "$contents/MacOS/$exe"; do
  if [ -f "$program" ]; then "${sign[@]}" --entitlements data/macos/entitlements.plist "$program"; fi
done
"${sign[@]}" --entitlements data/macos/entitlements.plist "$app"
codesign --verify --deep --strict "$app"

name="rocket-vibe-desktop-$version-macos-arm64"
if [ "$app_kind" = gpui ]; then name="rocket-vibe-desktop-gpui-$version-macos-arm64"; fi
mkdir -p dist/dmg
cp -R "$app" dist/dmg/
ln -s /Applications dist/dmg/Applications
rm -f "dist/$name.dmg"
# hdiutil fails now and then on CI runners.
for try in 1 2 3; do
  hdiutil create -volname RocketVibe -srcfolder dist/dmg -format UDZO "dist/$name.dmg" && break
  [ "$try" = 3 ] && exit 1
  rm -f "dist/$name.dmg"
  sleep 15
done
rm -rf dist/dmg
if [ "$identity" != - ]; then codesign --force --sign "$identity" --timestamp "dist/$name.dmg"; fi
echo "dist/$name.dmg"
