# DEC-20270102-31ee8e Hold and resume from a Teams desktop call

**Kind** Rule

**Status** active

**Who** Implementer choice for the call windows using DEC-20270102-a9ca22.

**When** 2027-01-02

**What** GPUI, GTK and SwiftUI show the same localized controls above the microphone and leave buttons. Show Hold on connected eligible pairs, Resume while putting the call on hold or while held, and the time since Teams accepted Hold. On Hold failure explain that the other person cannot hear the user and offer retry where possible or Back to the call. A share stops when the user requests Hold, so its notice must remain accurate even if Teams refuses. A failed Resume offers only retry. Returning to a replacement requires an explicit action.

**Why** The user must know when audio and video are off. Returning from a refused Hold differs from resuming an accepted one. Deriving button visibility and action validation from the same state keeps hidden and stale controls from reopening media.

**Where** `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-desktop/src/voice.rs`, `apps/desktop/crates/rv-gpui/src/native_call.rs`, `apps/desktop/crates/rv-gtk/src/native_call.rs`, `apps/desktop/crates/rv-ffi/src/jitsi_call.rs`, `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift`. The catalog also updates `docs/protocol/rocketchat-inventory.json` and `docs/protocol/rocketchat-inventory.md`.

**Tests** `apps/desktop/crates/rv-desktop/src/voice.rs`, `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/crates/rv-core/tests/voice.rs`.

**Evidence** Call status and action tests cover a connected pair, a queued Resume, timing, recovery, replacement, reconnecting and the end of the call. Fake Teams calls exercise the controller under the controls.

**Revisit** Verify with two Teams accounts before announcing support. Mobile needs a separate connection to its media engine.
