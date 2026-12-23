# DEC-20261223-e95307 One row per Teams send, however many copies Teams stored

**Kind** Rule

**Status** active

**Who** The maintainer reported the duplicate (2026-12-23); an agent chose the rules below.

**When** 2026-12-23

**What** An explicit Retry of a failed Teams send first looks for its client id in the conversation, and posts only when no copy is found or the answer stays uncertain. A POST Teams accepted is delivered at once under the id it answered, without waiting for the read-back. When Teams holds several messages of mine under one client id, the apps show the oldest, and an edit or a delete goes to every copy.

**Why** Teams stores a new message for each POST of the same `clientmessageid`, and its own clients show one. A retry after a missed read-back therefore made two messages that only our apps showed twice. Posting on an uncertain Retry stays: the person asked for it, and the copies collapse.

**Where** `apps/desktop/crates/rv-core/src/outbox.rs` `apps/desktop/crates/rv-core/src/store.rs` `apps/desktop/crates/rv-core/src/teams/sync.rs` `apps/desktop/crates/rv-core/src/teams/actions.rs` `packages/provider-teams/src/outbox.ts#TeamsOutbox` `packages/provider-teams/src/sync.ts` `packages/provider-teams/src/index.ts` `packages/provider-api/src/rows.ts` `packages/provider-api/src/sync.ts` `apps/mobile/db/store.ts` `apps/mobile/db/upserts.ts` `apps/mobile/db/schema.ts` `apps/mobile/db/migrations/0034_sent_copies.sql` `apps/mobile/db/migrations/meta/0034_snapshot.json` `apps/mobile/db/migrations/meta/_journal.json` `apps/mobile/db/migrations/migrations.js`

**Tests** `apps/desktop/crates/rv-core/tests/teams.rs` `packages/provider-teams/src/provider.test.ts` `apps/mobile/db/outboxStore.test.ts` `apps/mobile/db/schema.test.ts`

**Evidence** Probed 2026-12-23 in a self chat: three POSTs of one client id, seconds and minutes apart, each answered 201 with a new id, and the history held three messages. Teams' own clients showing one is read from a report, not probed.

**Revisit** If Teams starts deduplicating on the client id, or answers a replay with the first id.
