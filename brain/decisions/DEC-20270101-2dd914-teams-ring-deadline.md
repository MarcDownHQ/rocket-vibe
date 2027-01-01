# DEC-20270101-2dd914 Incoming Teams calls ring for up to one minute

**Kind** Rule

**Status** active

**Who** The maintainer requested reliable Teams calls. The implementing agent chose the one-minute fallback from the call reliability plan. The exact tenant setting has not been measured.

**When** 2027-01-01

**What** Keep a Teams invitation available for up to 60 seconds from its first arrival on desktop and mobile. Stop earlier when the call ends or someone answers it. Neither a duplicate invitation nor a switch to the foreground starts another minute. Android uses the remaining time for the notification and its answer nonce, with the existing nonce grace period.

**Why** A 45-second cutoff could hide a call while the caller was still waiting. Teams may end an invitation sooner. The time limit bounds a lost end event.

**Where** `apps/desktop/crates/rv-core/src/session.rs`, `apps/mobile/lib/teamsRings.test.ts`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceRinging.kt`, `apps/mobile/modules/voice/android/src/test/java/com/rocketvibe/voice/VoiceRingingTest.kt`, `docs/protocol/rocketchat-inventory.json`, `docs/protocol/rocketchat-inventory.md`, `packages/provider-api/src/calls.ts`, `packages/provider-teams/src/callRecord.test.ts`.

**Tests** `apps/desktop/crates/rv-core/src/session.rs`, `apps/mobile/lib/teamsRings.test.ts`, `apps/mobile/modules/voice/android/src/test/java/com/rocketvibe/voice/VoiceRingingTest.kt`, `packages/provider-teams/src/callRecord.test.ts`.

**Evidence** The desktop and mobile clocks exercise expiry and early pickup. The Kotlin test covers short remaining times and the original limit for other calls. DEC-20270101-bb34c0 describes the Android handoff.

**Revisit** When a live tenant supplies an explicit invitation expiry or observations show a different maximum.
