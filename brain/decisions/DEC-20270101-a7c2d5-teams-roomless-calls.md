# DEC-20270101-a7c2d5 Teams calls without a chat

**Kind** Rule

**Status** active

**Who** The maintainer asked for reliable incoming Teams calls. The implementing agent chose an internal key for calls without a room.

**When** 2027-01-01

**What** Ring an incoming Teams call with a caller and correlation ID even when there is no chat. Keep a supplied name and show the phone number for a telephone caller. Use a localized fallback for an unnamed caller and label a group. Use the invitation’s answer and rejection links and omit chat navigation when no conversation exists. When no answer is possible, explain that and keep Decline. Remember the last 200 ended call IDs so a delayed invitation cannot ring again.

**Why** Direct chat IDs can only be derived for two work accounts. A phone number, a personal account or a group without a named chat still has its own invitation. A synthetic key beginning with `teams-ring:` keeps it separate from chat IDs and must never start a fresh call.

**Where** Core and bindings in `apps/desktop/crates/rv-core/src/call_ring.rs`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/src/session.rs#teams_call`, `apps/desktop/crates/rv-core/src/teams/sync.rs`, `apps/desktop/crates/rv-ffi/src/background.rs`, `apps/desktop/crates/rv-ffi/src/lib.rs`, `apps/desktop/crates/rv-ffi/src/whatsapp.rs`. Linux in `apps/desktop/crates/rv-gpui/src/chat_calls.rs`, `apps/desktop/crates/rv-gpui/src/chat_voice.rs`, `apps/desktop/crates/rv-gpui/src/notifier.rs`, `apps/desktop/crates/rv-gpui/src/notifier/desktop.rs`, `apps/desktop/crates/rv-gpui/src/window_rings.rs`, `apps/desktop/crates/rv-gtk/src/chat_call_ring.rs`, `apps/desktop/crates/rv-gtk/src/notifier.rs`, `apps/desktop/crates/rv-gtk/src/window.rs`. macOS in `apps/desktop/macos/Sources/RocketVibe/CallWindow.swift`, `apps/desktop/macos/Sources/RocketVibe/Notifier.swift`, `apps/desktop/macos/Sources/RocketVibe/RocketVibeApp.swift`, `apps/desktop/macos/Sources/RocketVibe/Voice.swift`, `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`. Call handling in `apps/mobile/lib/call.ts`, `apps/mobile/lib/callRing.ts`, `apps/mobile/lib/teamsRings.ts`, `packages/provider-api/src/calls.ts`, `packages/provider-teams/src/calls.ts`, `packages/provider-teams/src/index.ts#callSignal`. Mobile prompts in `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/IncomingCallActivity.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceRinging.kt`, `apps/mobile/modules/voice/index.ts`, `apps/mobile/ui/callRing.tsx`, `apps/mobile/ui/messages.ts`, `apps/mobile/ui/teamsRings.ts`, `apps/mobile/ui/voice.tsx`.

**Tests** `apps/desktop/crates/rv-gpui/src/notifier/desktop/tests.rs`, `apps/mobile/lib/call.test.ts`, `apps/mobile/lib/callRing.test.ts`, `apps/mobile/lib/teamsRings.test.ts`, `packages/provider-teams/src/calls.test.ts`, `apps/desktop/crates/rv-core/src/session.rs`.

**Evidence** Synthetic invitations exercise phone, personal and group identities, their action links and an invitation delivered after its cancellation.

**Revisit** Compare the synthetic invitations with live calls from those three sources. Keep personal details and action links out of logs.
