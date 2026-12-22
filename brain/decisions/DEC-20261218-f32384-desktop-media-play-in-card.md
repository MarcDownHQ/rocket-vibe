# DEC-20261218-f32384 Desktop media play inside their card and keep their place

**Kind** Rule

**Status** active

**Who** unknown, implemented in 0a9821667 (video attachments), d761807d8 and 4194cf741 (video sites).

**When** 2026-10-01

**What** On desktop a video attachment plays in its own 16:9 card from a local copy, and a YouTube, Dailymotion or Vimeo link plays in its card through the platform's web view (WebKitGTK on Linux, WKWebView on macOS, WebView2 on Windows) laid over the card and clipped to it; a card reserves its height before its media loads and shrinks with a narrow window keeping its proportions; where GTK has no media backend, GStreamer's playbin stands in.

**Why** A card that changes size while loading makes the timeline jump under the reader; the mobile ban on WebViews (DEC-20261218-190b18) is a React Native constraint, and desktop users expect a video to play where it is shown; Homebrew's GTK on macOS and some Windows builds ship without a media backend.

**Where** `apps/desktop/crates/rv-gtk/src/video.rs` `apps/desktop/crates/rv-gtk/src/player.rs` `apps/desktop/crates/rv-gtk/src/gst_stream.rs` `apps/desktop/crates/rv-gtk/src/sizer.rs` `apps/desktop/crates/rv-native/src/macos_player.rs` `apps/desktop/crates/rv-native/src/windows_player.rs` `apps/desktop/crates/rv-core/src/player.rs` `apps/desktop/macos/Sources/RocketVibe/Player.swift`

**Tests** `apps/desktop/crates/rv-core/src/player.rs`

**Evidence** Commits 0a9821667 (2026-09-29, a video player that keeps its place), a0bcc27e3 (2026-09-28, fit cards in a narrow window), 8f9d0b2d9 (2026-09-29, play where GTK has no media backend), d761807d8 and 4194cf741 (2026-10-01, inline video sites). brain/features/media-playback.md, Desktop. Only rv-core's link recognition has tests; the players are checked by hand.

**Revisit** If a video site forbids embedding in a third-party web view, or GTK gains a media backend on every platform.
