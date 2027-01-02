# DEC-20270102-46ff94 Teams sharing border

**Kind** Rule

**Status** active

**Who** The maintainer chose an in-call preview outline across clients and system capture indicators outside the app. The implementing agent chose red and the live-state conditions.

**When** 2027-01-02

**What** Mark the local Teams screen preview in the call and full screen while connected, after acceptance and a captured picture. Keep the outline off cameras and incoming presentations. Leave indicators outside the app to the operating system.

**Why** A capture request can wait for acceptance or fail. Drawing the border on the preview works even when a system picker withholds the target window or display.

**Where** `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-ffi/src/jitsi_call.rs`, `apps/desktop/crates/rv-gpui/src/call_full.rs`, `apps/desktop/crates/rv-gpui/src/call_parts.rs`, `apps/desktop/crates/rv-gtk/src/chat_voice.rs`, `apps/desktop/crates/rv-gtk/src/native_call.rs`, `apps/desktop/crates/rv-gtk/src/style.rs`, `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift`, `apps/mobile/lib/callStage.ts`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/ui/voice.tsx`.

**Tests** `apps/desktop/crates/rv-core/src/voice.rs` and `apps/mobile/lib/callStage.test.ts` cover pending capture, acceptance, reconnect, stop and call end.

**Evidence** The call state tracks permission, local capture and connection separately. The stage can show a different participant.

**Revisit** If a platform can identify and mark the actual capture target without adding to the captured pixels, consider a system-level border there.
