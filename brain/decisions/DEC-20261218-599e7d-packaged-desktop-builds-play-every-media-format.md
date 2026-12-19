# DEC-20261218-599e7d Every packaged desktop build must play Ogg, AAC and H.264 media

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent in a9dc4f988 and 45f3d74f0 after audio and video failed to play on Windows.

**When** 2026-09-29

**What** CI opens the gallery smoke of each packaged build (Linux AppImage, Windows, macOS) and plays an Ogg Opus voice message, an AAC m4a voice message and an H.264 MP4 video through GTK's media stream, as the message cards play them; a file that does not play fails the build.

**Why** Playback depends on GStreamer plugins each package must carry, and a missing plugin is invisible until a user opens a voice message; the formats are the ones the apps record or receive (Ogg from GTK and Android, m4a from SwiftUI and iOS, MP4 video).

**Where** `apps/desktop/crates/rv-gtk/src/smoke.rs#media` `apps/desktop/tests/media/*`

**Tests** `.github/workflows/desktop.yml` sets RV_SMOKE_MEDIA to `apps/desktop/tests/media/voice.ogg`, `apps/desktop/tests/media/voice.m4a` and `apps/desktop/tests/media/video.mp4` on each platform

**Evidence** Commits a9dc4f988 (fix: audio and video play on Windows) and 45f3d74f0 (the CI check and the three fixtures), both 2026-09-29.

**Revisit** If playback leaves GStreamer for a platform API.
