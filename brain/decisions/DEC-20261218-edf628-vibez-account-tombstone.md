# DEC-20261218-edf628 Deleting a Vibez account tombstones it and keeps its messages

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-07

**What** Deleting a Vibez account clears everything personal and its credentials, renames it `deleted-<id>` (a reserved prefix), shows it as Deleted user, keeps its messages, and retires its former username for good; Rocket.Chat keeps its own erasure behaviour, which the confirmation states.

**Why** Removing the row would break every message's author reference and erase other people's conversations; a reused username would let old mentions, links and screenshots name someone else.

**Where** `apps/server/src/admin.rs#tombstone`; `apps/server/migrations/0051_administration.sql` creates retired_usernames; `apps/server/src/invitations.rs` refuses retired names. `apps/mobile/lib/deletedUser.ts#isDeletedUsername`

**Tests** `apps/server/tests/admin.rs` (deletion_tombstones_the_account_and_keeps_its_messages). `apps/mobile/lib/deletedUser.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Contract in docs/protocol/ADMINISTRATION.md, Account deletion.

**Revisit** If a data-protection request requires erasing message content too.
