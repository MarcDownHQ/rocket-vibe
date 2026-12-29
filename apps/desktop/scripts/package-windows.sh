#!/usr/bin/env bash
# After a release build, in an MSYS2 UCRT64 shell: a folder, zipped, that
# runs on a Windows without MSYS2 (the exe, the DLLs it and its plugins
# load, GStreamer plugins for recording and playback).
#   scripts/package-windows.sh <version>
# The voice sidecar comes prebuilt with MSVC (voice/README.md): $RV_VOICE, else
# dist/voice/rv-voice.exe, put next to the exe; without it the app offers no
# voice, a failure when RV_VOICE_REQUIRED=1 (CI).
set -euo pipefail
cd "$(dirname "$0")/.."
version=$1
exe=rocket-vibe.exe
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
# Media Foundation supplies AAC. OpenH264 needs the MP4 stream parsed into byte-stream access units.
for plugin in coreelements gio audioconvert audioresample autodetect wasapi wasapi2 directsound opus vorbis ogg \
  playback typefindfunctions audioparsers isomp4 matroska videoconvertscale videofilter videoparsersbad openh264 volume mediafoundation app; do
  cp "$prefix/lib/gstreamer-1.0/libgst$plugin.dll" "$out/lib/gstreamer-1.0/"
done

# Every DLL from the MSYS2 prefix that the exe, or the plugins pull in.
ldd "$out/bin/$exe" "$out"/lib/gstreamer-1.0/*.dll \
  | awk '$3 ~ /^\/ucrt64\// {print $3}' | sort -u | xargs -r cp -t "$out/bin/"

scripts/fetch-dictionaries.sh "$out/share/hunspell"
cp README.md "$out/"

(cd dist && rm -f "$name.zip" && zip -qr "$name.zip" "$name")
echo "dist/$name.zip"
