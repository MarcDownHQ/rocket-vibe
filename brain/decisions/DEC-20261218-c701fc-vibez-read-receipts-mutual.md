# DEC-20261218-c701fc Vibez read receipts are mutual, small rooms only, through the live frame

**Kind** Rule

**Status** active

**Who** unknown, recorded in 1742fee8e.

**When** 2026-10-11

**What** Turning read receipts off hides both my reads and the others' from me; receipts exist only in rooms of at most 50 members and ride the live snapshot frame, with no route or durable event of their own.

**Why** No one reads without being read, as in familiar messaging apps; above 50 members a seen-by list is noise and the frame would grow; the snapshot already reaches every client every 2 seconds.

**Where** `apps/server/src/live.rs`; `apps/server/src/profiles.rs`; `apps/server/migrations/0056_read_receipts.sql`; `apps/mobile/lib/readReceipts.ts#readersAt`. `apps/desktop/crates/rv-core/src/native/receipts.rs`; `apps/web/src/receipts.ts#seen`; `apps/mobile/ui/readReceipts.tsx`

**Tests** `apps/server/src/live.rs` unit test (read_receipts_follow_the_reads_both_ways_and_skip_large_rooms); `apps/mobile/lib/readReceipts.test.ts`; `apps/web/tests/receipts.test.ts`; `apps/web/tests/receipts.mjs`.

**Evidence** Moved from brain/decisions.md, section 'Push'.

**Revisit** If larger rooms need receipts or the live frame becomes a bottleneck.
