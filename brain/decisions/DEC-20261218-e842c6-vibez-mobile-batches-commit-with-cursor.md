# DEC-20261218-e842c6 Vibez batches and their cursor commit together on mobile

**Kind** Rule

**Status** active

**Who** unknown, implemented in 205b19697.

**When** 2026-09-30

**What** The mobile Vibez runner applies each live batch or snapshot in one SQLite transaction with its cursor, assembles snapshot pages at one fixed watermark before writing, and orders messages, reads and favourites by the server's exact positions and decimal ranks, never by clocks or rounded JavaScript numbers.

**Why** A crash between a batch and its cursor would replay or skip events; mixed watermarks would assemble a room that never existed; clocks and floating point reorder messages.

**Where** `apps/mobile/providers/vibez/chat.ts` `apps/mobile/providers/vibez/readStates.ts`

**Tests** `apps/mobile/providers/vibez/chat.test.ts` `apps/mobile/providers/vibez/snapshot.test.ts` `apps/mobile/providers/vibez/readStates.test.ts` `apps/mobile/providers/vibez/roomAccess.test.ts` `apps/mobile/providers/vibez/roomLinks.test.ts` `apps/mobile/providers/vibez/testDatabase.ts`

**Evidence** Commits 205b19697 (2026-09-30, durable SQLite replay) and 19871f050 (2026-10-02, personal read cache).

**Revisit** If the Vibez journal moves to the shared Rust core on mobile.
