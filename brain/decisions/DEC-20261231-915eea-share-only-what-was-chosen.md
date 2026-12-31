# DEC-20261231-915eea Share only what was chosen

**Kind** Rule

**Status** active

**Who** The maintainer requires screen sharing in calls that can be relied on, both ways. The implementing agent chose the refusal in the sidecar and the app's own picker on macOS.

**When** 2026-12-31

**What** The desktop apps never pick a screen for the user. The share button of a call window opens the same picker as a Vibez room, even with one screen. Closing it changes nothing. Where the system asks by itself (Wayland's portal), the picker offers the quality only. The sidecar enforces the rule: outside Wayland, a share that names no source, or one that is gone, captures nothing and answers `screen_unchosen`, which the call says in words. On macOS the picker first checks the screen recording permission and, without it, says so with a button to the setting.

**Why** A call window used to send the first screen at once: with several screens it could be the wrong one, which is also a privacy fault, and one window could not be shared alone. A rule kept only by the interface comes back with the next button that forgets it. macOS has a picker of its own, which needs no permission, but it would open from the sidecar, a process without a window, and nobody has run that; the rooms' picker already worked there.

**Where** `apps/desktop/voice/src/video.rs#desktop`, `apps/desktop/crates/rv-voice-protocol/src/lib.rs`, `apps/desktop/crates/rv-core/src/voice.rs#share_refusal`, `apps/desktop/crates/rv-core/src/call_record.rs`, `apps/desktop/crates/rv-core/src/native/voice.rs#share_screen`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-desktop/src/voice.rs#call_status`, `apps/desktop/crates/rv-gpui/src/voice_menu.rs#share_picker`, `apps/desktop/crates/rv-gpui/src/native_call.rs`, `apps/desktop/crates/rv-gtk/src/chat_voice.rs#share_picker`, `apps/desktop/crates/rv-gtk/src/native_call.rs`, `apps/desktop/crates/rv-ffi/src/jitsi_call.rs`, `apps/desktop/crates/rv-ffi/src/native_voice.rs#sources`, `apps/desktop/crates/rv-ffi/src/lib.rs#share_quality`, `apps/desktop/macos/Sources/RocketVibe/Voice.swift#ShareTarget`, `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift`, `apps/desktop/macos/Sources/RocketVibeKit/VoiceModel.swift#CallSharing`, `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`, `.github/workflows/desktop-voice.yml`

**Tests** `apps/desktop/voice/src/video.rs` (nothing_is_captured_until_something_that_is_there_is_chosen), `apps/desktop/crates/rv-core/tests/voice.rs`, `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs`, `apps/desktop/crates/rv-core/tests/teams_media.rs`, `apps/desktop/crates/rv-gtk/src/smoke.rs`

**Evidence** 2026-12-31, the real sidecar on an X11 server with two monitors, one red and one blue, and a green window: no source, an unknown screen and an unknown window each captured nothing and answered `screen_unchosen`; each monitor was captured alone, in its own colour; the window came out alone at its own size. The GPUI app on X11, its call window over the same sidecar: the picker opened with both tabs and their pictures, Escape left the call as it was, a chosen window was shared, and one closed before Share was pressed gave "Choose what to share." The three two-way media tests of a Teams call pass. Not run: the SwiftUI picker and its permission step, Windows, GTK, a live Teams call. See [native calls](../architecture/native-calls.md#video-in-native-calls-2026-11-12).

**Revisit** When macOS's own picker is shown to open from the sidecar on a Mac: it would replace the permission step.
