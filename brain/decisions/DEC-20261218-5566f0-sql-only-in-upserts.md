# DEC-20261218-5566f0 The mobile SQL lives in upserts.ts and is tested as sent

**Kind** Rule

**Status** active

**Who** unknown, implemented in 9fbbb1f06.

**When** 2026-07-10

**What** Every SQL statement the app runs is a constant in apps/mobile/db/upserts.ts, executed as-is by the tests on node:sqlite, instead of Drizzle's query builder.

**Why** The tests then exercise the exact query the app sends.

**Where** `apps/mobile/db/upserts.ts`; `apps/mobile/db/schema.ts`.

**Tests** `apps/mobile/db/upserts.test.ts`; `apps/mobile/db/schema.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Data model'.

**Revisit** If the query count makes a single module unmanageable.
