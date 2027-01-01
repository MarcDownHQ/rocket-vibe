# DEC-20270101-76d2dc Teams call handoff

**Kind** Rule

**Status** active

**Who** The maintainer requested reliable Teams calls. The implementing agent chose a shared desktop controller and a separate mobile follow-up.

**When** 2027-01-01

**What** When a Teams call is active, offer End and answer for another invitation that can attach. End the original only after attachment and preparation of the new sidecar. Wait for the old microphone process to exit before enabling the new one. A stale invitation cannot end a newer call.

**Why** Independent call windows could otherwise capture audio simultaneously. Ending the first call on click loses a working connection when the caller has already hung up.

**Where** `apps/desktop/crates/rv-core/src/call_ring.rs`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/src/session.rs`, `apps/desktop/crates/rv-core/src/teams_call.rs`, `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-ffi/src/background.rs`, `apps/desktop/crates/rv-ffi/src/lib.rs`, `apps/desktop/crates/rv-ffi/src/whatsapp.rs`, `apps/desktop/crates/rv-gpui/src/chat_calls.rs`, `apps/desktop/crates/rv-gpui/src/notifier.rs`, `apps/desktop/crates/rv-gpui/src/notifier/desktop.rs`, `apps/desktop/crates/rv-gpui/src/window_rings.rs`, `apps/desktop/crates/rv-gtk/src/chat_call_ring.rs`, `apps/desktop/crates/rv-gtk/src/notifier.rs`, `apps/desktop/crates/rv-gtk/src/window.rs`, `apps/desktop/macos/Sources/RocketVibe/Notifier.swift`, `apps/desktop/macos/Sources/RocketVibe/RocketVibeApp.swift`, `apps/desktop/macos/Sources/RocketVibe/Voice.swift`.

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs`, `apps/desktop/crates/rv-core/src/call_ring.rs` and `apps/desktop/crates/rv-gpui/src/notifier/desktop/tests.rs`.

**Evidence** Two fake sidecars contend for one exclusive device lock. The integration test delays attachment, refuses it with muted and open microphones, verifies a single leave and attempts a stale replacement.

**Revisit** Verify real second calls across desktop accounts and implement the equivalent switch in the shared mobile voice engine.
