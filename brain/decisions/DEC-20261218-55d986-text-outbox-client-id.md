# DEC-20261218-55d986 Text outbox with a client-side id, confirmed before failing

**Kind** Rule

**Status** active

**Who** unknown, implemented in be348a5ec.

**When** 2026-07-10

**What** Each text message gets a 24-hex client _id before display and is sent from a persistent outbox; a 400 on replay is confirmed with chat.getMessage before the message is declared failed.

**Why** The server refuses a second message with the same _id, so no duplicate can be created after a crash, but its replay answers 400 rather than success, which alone cannot tell delivered from refused.

**Where** `apps/mobile/lib/outbox.ts#OutboxEngine`; `apps/mobile/lib/outbox.ts#idFromBytes`; `apps/desktop/crates/rv-core/src/outbox.rs`; `packages/provider-api/src/outbox.ts`.

**Tests** `apps/mobile/lib/outbox.test.ts`; `apps/desktop/crates/rv-core/tests/outbox.rs`. `apps/desktop/crates/rv-core/tests/delete.rs`

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Implemented in be348a5ec (2026-07-10); replay behaviour probed on 8.5 (brain/architecture/rocket-chat-facts.md).

**Revisit** If Rocket.Chat makes a replayed _id answer idempotently.
