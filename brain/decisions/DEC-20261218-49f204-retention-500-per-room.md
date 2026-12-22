# DEC-20261218-49f204 Keep 500 messages per room locally

**Kind** Rule

**Status** active

**Who** unknown, implemented in 0109d0090 during audit workstream 3.

**When** 2026-07-28

**What** Each room keeps its newest 500 messages, purged with a partitioned DELETE that spares optimistic rows and thread roots; desktop and web use the same figure.

**Why** The local store must stay bounded on a phone while keeping enough history to read offline; optimistic rows and thread roots are still needed.

**Where** `apps/mobile/db/store.ts#MESSAGES_KEPT_PER_ROOM`; `apps/mobile/db/upserts.ts#APPLY_RETENTION`; `apps/desktop/crates/rv-core/src/store.rs#MESSAGES_KEPT_PER_ROOM`; `apps/web/src/store.ts#MESSAGES_KEPT_PER_ROOM`.

**Tests** `apps/mobile/db/upserts.test.ts`. `apps/web/tests/retention.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Data model'. Retention added in 0109d0090 (2026-07-28).

**Revisit** If people need longer offline history or storage becomes a complaint.
