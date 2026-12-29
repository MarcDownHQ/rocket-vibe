# DEC-20261229-7eddea Desktop video playback

**Kind** Rule

**Status** active

**Who** The maintainer reported black video on Windows. The implementation agent chose the decoder and verification.

**When** 2026-12-29

**What** Bundle the H.264 parser, OpenH264 decoder and orientation filter on Windows. For video cards require a decoded video track. Require the gallery MP4 to upload a picture even when the audio plays.

**Why** The Media Foundation plugin can decode AAC while an MP4 has no decodable picture. A ready audio stream can pass an audio-only check.

**Where** `apps/desktop/crates/rv-gpui/src/files.rs`, `apps/desktop/crates/rv-gpui/src/gst_stream.rs`, `apps/desktop/crates/rv-gpui/src/smoke/gallery.rs`, `apps/desktop/crates/rv-gpui/src/video.rs`, `apps/desktop/scripts/check-package-windows.ps1`, `apps/desktop/scripts/package-windows.sh`.

**Tests** `apps/desktop/crates/rv-gpui/src/smoke/gallery.rs#media`, `apps/desktop/scripts/check-package-windows.ps1`, `apps/desktop/tests/media/video.mp4`.

**Evidence** The former plugin set failed to decode video-only H.264. Adding the parser and decoder produced frames. The gallery test with the H.264 decoder disabled rejected the audio-bearing MP4 and accepted the M4A. See [Media Foundation elements](https://gstreamer.freedesktop.org/documentation/mediafoundation/) and [OpenH264 input](https://gstreamer.freedesktop.org/documentation/openh264/openh264dec.html).

**Revisit** When the Windows backend or supported file types change.
