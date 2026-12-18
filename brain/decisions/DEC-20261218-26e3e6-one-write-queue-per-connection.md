# DEC-20261218-26e3e6 One write queue per SQLite connection

**Kind** Rule

**Status** active

**Who** The 2026-07-25 audit found the race; the fix was implemented in fa76321f8.

**When** 2026-07-28

**What** All writes on a SQLite connection, drafts included, go through that connection's single write queue.

**Why** Transactions are per connection and not reentrant: a write issued during an open BEGIN is absorbed into it and silently rolled back if the batch fails; this was the most dangerous race of the audit.

**Where** `apps/mobile/db/writeQueue.ts#createWriteQueue`; `apps/mobile/db/client.ts`.

**Tests** `apps/mobile/db/outboxStore.test.ts`. `apps/mobile/lib/testStore.ts` `apps/mobile/lib/testStore.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Data model'. Audit workstream 2 (apps/mobile/WORKSTREAMS.md); fix fa76321f8 (2026-07-28).

**Revisit** If the app moves to a driver with nested transactions or one connection per writer.
