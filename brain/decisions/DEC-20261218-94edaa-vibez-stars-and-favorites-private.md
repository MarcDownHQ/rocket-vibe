# DEC-20261218-94edaa Stars and favorites are private, pins are public

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 3931fdc7a).

**When** 2026-10-01

**What** A pin is room state everyone in the room sees; a star and a room favorite belong to the account, versioned independently and personalised into the reader's own projection only.

**Why** What one person saves for later says nothing to the others and must not leak through the shared room state.

**Where** `apps/server/src/marks.rs#apply` `apps/server/src/marks.rs#personalize` `apps/server/src/room_reads.rs#favorite`

**Tests** `apps/server/tests/room_reads.rs` `apps/server/tests/server.rs`

**Evidence** Commits 3931fdc7a (marks.rs) and da690aa92 (favorites in room_reads.rs).

**Revisit** If shared bookmarks per room are wanted.
