# DEC-20261227-553d5f Skip redundant SQLite work after mobile catch-up

**Kind** Rule

**Status** active

**Who** The implementing agent chose the two shortcuts to reduce post-catch-up work.

**When** 2026-12-27

**What** If every room in the pre-request snapshot is still live, keep the write queue barrier and skip the purge transaction. Otherwise use the same snapshot and seven deletes. Count all rows per room through the existing room index and rank confirmed messages only in rooms whose count exceeds the quota. Keep the exemptions in DEC-20261218-49f204.

**Why** A covered snapshot cannot lose a room. Counting optimistic rows may select an extra room for ranking but can never hide a room that needs trimming. Counting only by room lets SQLite read the covering index without fetching message bodies.

**Where** `apps/mobile/db/store.ts#purgeMissingRooms`, `apps/mobile/db/upserts.ts#APPLY_RETENTION`

**Tests** `apps/mobile/db/maintenance.test.ts`, `apps/mobile/db/upserts.test.ts`, `apps/mobile/scripts/benchmark-maintenance.mjs`

**Evidence** The mobile data page records the fixture, measurements and reproduction steps. SQLite 3.54.1 reported `SCAN messages USING COVERING INDEX idx_messages_room_ts` for the count.

**Revisit** If most rooms regularly exceed the quota or a schema change alters the query plan.
