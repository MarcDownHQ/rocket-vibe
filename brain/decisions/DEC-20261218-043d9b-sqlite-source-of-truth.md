# DEC-20261218-043d9b Local SQLite is the source of truth, the UI a projection

**Kind** ADR

**Status** active

**Who** The maintainer.

**When** 2026-07-10

**What** WebSocket and REST events are written as idempotent upserts into the account's SQLite database and screens observe it through live queries; the real-time flow is never kept in an in-memory store.

**Why** It is the direct remedy to the official app's stacked subscriptions, duplicated messages and frozen sends.

**Where** `apps/mobile/db/upserts.ts`; `apps/mobile/db/store.ts#createStore`; `packages/provider-api/src/sync.ts#SyncEngine`. `apps/desktop/crates/rv-core/src/sync.rs` `apps/desktop/crates/rv-core/src/diff.rs`; `apps/mobile/ui/liveQuery.ts#useCoalescedLiveQuery` `apps/mobile/lib/sync.ts` `apps/mobile/lib/normalize.ts#toMessage`; `packages/provider-api/src/rows.ts`; `crates/rv-provider/src/normalize.rs#to_message`

**Tests** `apps/mobile/lib/sync.test.ts`; `apps/mobile/db/upserts.test.ts`. `apps/desktop/crates/rv-core/tests/sync.rs` `apps/desktop/crates/rv-core/tests/chat_events.rs` `apps/desktop/crates/rv-core/tests/common/mod.rs`; `crates/rv-provider/src/normalize.rs`

**Evidence** Moved from brain/decisions.md, section 'Data model'. Implemented in 9fbbb1f06 (2026-07-10).

**Revisit** If a screen needs data that cannot be expressed as rows (for example streaming media state).

**Alternatives** An in-memory store fed by the socket, as the official app does.

**Consequences** Every provider must translate its events into the neutral rows; volatile data stays out (see the volatile-state record).
