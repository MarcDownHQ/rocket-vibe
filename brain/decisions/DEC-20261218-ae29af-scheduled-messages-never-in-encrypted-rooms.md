# DEC-20261218-ae29af Scheduled messages are never offered in encrypted rooms

**Kind** Rule

**Status** active

**Who** unknown, implemented by an agent in 4628c58bd (server), e5b2ddb60 (desktop) and 6fbe09f16 (mobile).

**When** 2026-10-11

**What** Scheduling is refused in an end-to-end encrypted room: the Vibez server answers 409 `encrypted_room` when a message is scheduled and checks again at send time, and every app hides "Send later" in such a room and maps that refusal to its own message.

**Why** A scheduled message is sent by the server, which must never hold an encrypted room's plaintext.

**Where** `apps/server/src/scheduled.rs#schedule` `apps/server/src/scheduled.rs#send` `apps/desktop/crates/rv-core/src/native/scheduled.rs#can_schedule` `apps/desktop/crates/rv-core/src/native/scheduled.rs#failure_key` `apps/desktop/macos/Sources/RocketVibeKit/ScheduledModel.swift` `apps/mobile/ui/composer.tsx#canSendLater` `apps/mobile/ui/scheduled.ts#encrypted_room` `apps/web/src/app.ts#canSchedule`

**Tests** `apps/desktop/crates/rv-core/tests/native_scheduled.rs` covers the hidden entry and the encrypted_room refusal; `apps/desktop/crates/rv-core/src/native/scheduled.rs` covers the reason mapping

**Evidence** Commits 4628c58bd (server), e5b2ddb60 (desktop), 6fbe09f16 (mobile), 2026-10-11; `docs/protocol/SCHEDULED.md`. Who chose the refusal is not recorded.

**Revisit** When the server can schedule an encrypted message prepared by the client, or encrypted rooms get device-held scheduling.
