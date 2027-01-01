# DEC-20261231-7fe598 A shared screen says it is awaited until its first picture

**Kind** Rule

**Status** active

**Who** The maintainer requires that screen sharing works both ways in a Teams call (2026-12-31). The implementing agent chose the words and where they show.

**When** 2026-12-31

**What** The stage of someone else's shared screen says "{name} is sharing, waiting for the picture…" until its first picture, and again when the picture goes while the share is still announced. It hides at the first picture. This side's own share never says it, nor does the full-screen view or a camera.

**Why** A share is announced before its picture arrives, and a picture may never come. An empty dark stage did not tell a share about to show from a broken call.

**Where** `apps/desktop/crates/rv-desktop/src/voice.rs#screen_waiting`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-gpui/src/call_parts.rs#stage`, `apps/desktop/crates/rv-gpui/src/chat_voice.rs`, `apps/desktop/crates/rv-gpui/src/native_call.rs`, `apps/desktop/crates/rv-gtk/src/chat_voice.rs#waiting_for`, `apps/desktop/crates/rv-gtk/src/native_call.rs`, `apps/desktop/crates/rv-gtk/src/style.rs`, `apps/desktop/macos/Sources/RocketVibe/Voice.swift`, `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift`, `apps/mobile/ui/voice.tsx#ScreenStage`, `apps/mobile/ui/messages.ts`, `apps/mobile/modules/voice/index.ts`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceVideoView.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt`, `apps/mobile/modules/voice/ios/VoiceVideoView.swift`, `apps/mobile/modules/voice/ios/VoiceModule.swift`, `apps/web/src/voice.ts`, `apps/web/src/extra.css`, `apps/web/src/gtk.css`, `apps/web/src/native-strings.generated.json`

**Tests** `apps/desktop/crates/rv-desktop/src/voice.rs`, `apps/web/tests/voice.mjs`

**Evidence** GPUI, a real call window on X11 with a scripted voice helper: said while no picture came, gone at the first one, back when the picture went, never said for the own share. Web, the real voice code in a headless browser: the same but for the picture that goes. Android, an emulator call with a scripted caller: said while the share had no picture, gone at the first one and when the share stopped, never said for the own share. GTK, SwiftUI and iPhone: compiled, not run.

**Revisit** If a share whose screen does not change is seen waiting although it once showed: Android and iPhone wait for the next frame each time the stage opens.
