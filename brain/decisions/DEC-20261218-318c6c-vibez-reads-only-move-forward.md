# DEC-20261218-318c6c Vibez read positions only move forward

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit da690aa92).

**When** 2026-10-02

**What** A room's and a thread's read position is monotone: a mark takes the greater of the stored and the proposed position, so a late or replayed read from another device never makes a room unread again; root and reply reads are kept apart.

**Why** Several devices mark the same room read out of order; letting an older one win would resurrect badges the user already cleared.

**Where** `apps/server/src/room_reads.rs#mark` `apps/server/src/room_reads.rs#position`

**Tests** `apps/server/tests/room_reads.rs` (threads_keep_roots_separate_and_reads_only_clear_the_observed_thread)

**Evidence** Commit da690aa92. docs/protocol/READ_STATE.md.

**Revisit** If an explicit "mark unread" is added (it would need its own operation, not a lower position).
