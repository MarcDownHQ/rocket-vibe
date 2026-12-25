#!/usr/bin/env bash
# After a release build, in an MSYS2 UCRT64 shell: a folder, zipped, that
# runs on a Windows without MSYS2 (the exe, the DLLs it and its plugins
# load, GStreamer plugins for recording and playback, schemas, icons).
#   scripts/package-windows.sh <version>
# The voice sidecar comes prebuilt with MSVC (voice/README.md): $RV_VOICE, else
# dist/voice/rv-voice.exe, put next to the exe; without it the app offers no
# voice, a failure when RV_VOICE_REQUIRED=1 (CI).
# RV_APP=gpui packages the GPUI app, which needs neither GTK's schemas, icons
# and image loaders nor fontconfig, instead of the GTK one.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$1
app=${RV_APP:-gtk}
exe=rocket-vibe-$app.exe
voice=${RV_VOICE:-dist/voice/rv-voice.exe}
if [ ! -f "$voice" ]; then
  if [ "${RV_VOICE_REQUIRED:-}" = 1 ]; then
    echo "no voice sidecar at $voice" >&2
    exit 1
  fi
  echo "warning: no voice sidecar at $voice, the package will not offer voice" >&2
  voice=
fi
# The licences of the crates the WhatsApp engine links into the app
# (desktop-whatsapp.yml), when given.
notice=${RV_WHATSAPP_LICENSES:-dist/whatsapp/rv-whatsapp-licenses-windows.txt}
name="rocket-vibe-desktop-$version-windows-x86_64"
if [ "$app" = gpui ]; then name="rocket-vibe-desktop-gpui-$version-windows-x86_64"; fi
out="dist/$name"
prefix=/ucrt64
rm -rf "$out"
mkdir -p "$out/bin" "$out/lib/gstreamer-1.0" "$out/share"
cp "target/release/$exe" "$out/bin/"
# The call window's WebView2 loader, which the exe loads at start: GNU builds link it as a DLL.
# Cargo's build directory layout changes between releases: any build output dir of the crate.
loader=$(find target -path "*webview2-com-sys*/out/x64/WebView2Loader.dll" -print -quit)
if [ -z "$loader" ]; then
  echo "no WebView2Loader.dll under target/" >&2
  exit 1
fi
cp "$loader" "$out/bin/"
# Static C runtime, no DLL of its own: rv-core looks for it beside the exe.
if [ -n "$voice" ]; then cp "$voice" "$out/bin/rv-voice.exe"; fi
if [ -f "$notice" ]; then cp "$notice" "$out/bin/rv-whatsapp-licenses.txt"; fi

# GStreamer finds its plugins in ../lib/gstreamer-1.0 next to its DLL.
# GTK reads the file through gio's giostreamsrc; Media Foundation decodes H.264 and AAC
# with what Windows already has.
for plugin in coreelements gio audioconvert audioresample autodetect wasapi wasapi2 directsound opus vorbis ogg \
  playback typefindfunctions audioparsers isomp4 matroska videoconvertscale volume mediafoundation; do
  cp "$prefix/lib/gstreamer-1.0/libgst$plugin.dll" "$out/lib/gstreamer-1.0/"
done
loaders=()
if [ "$app" = gpui ]; then
  # The app takes its frames from an appsink.
  cp "$prefix/lib/gstreamer-1.0/libgstapp.dll" "$out/lib/gstreamer-1.0/"
else
  cp -r "$prefix/lib/gdk-pixbuf-2.0" "$out/lib/"
  loaders=("$out"/lib/gdk-pixbuf-2.0/2.10.0/loaders/*.dll)
fi

# Every DLL from the MSYS2 prefix that the exe, the plugins or the loaders pull in.
ldd "$out/bin/$exe" "$out"/lib/gstreamer-1.0/*.dll ${loaders[@]+"${loaders[@]}"} \
  | awk '$3 ~ /^\/ucrt64\// {print $3}' | sort -u | xargs -r cp -t "$out/bin/"

if [ "$app" = gtk ]; then
  # fontconfig, which the app uses for text on Windows, finds its configuration in ../etc/fonts.
  mkdir -p "$out/etc" "$out/share/glib-2.0/schemas" "$out/share/icons"
  cp -r "$prefix/etc/fonts" "$out/etc/"
  cp "$prefix"/share/glib-2.0/schemas/*.xml "$out/share/glib-2.0/schemas/"
  glib-compile-schemas "$out/share/glib-2.0/schemas"
  cp -r "$prefix/share/icons/Adwaita" "$prefix/share/icons/hicolor" "$out/share/icons/"
  scripts/fetch-emoji-font.sh "$out/share/fonts"
fi
scripts/fetch-dictionaries.sh "$out/share/hunspell"
cp README.md "$out/"

(cd dist && rm -f "$name.zip" && zip -qr "$name.zip" "$name")
echo "dist/$name.zip"
