# DEC-20261218-3a861c A room's authority version rotates only on a policy change

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (migration 0063).

**When** 2026-10-02

**What** `authority_version` rotates only when a room's privacy kind or read-only policy changes, restoring an earlier value included; name, topic, avatar and voice edits move the details revision and the journal but keep authority and the reviewed MLS binding.

**Why** Rotating authority forces every reader to revalidate and every encrypted room to re-review its binding; doing it for a topic edit would churn clients and invalidate reads for no change in who may read.

**Where** `apps/server/src/room_details.rs#apply` `apps/server/src/room_avatars.rs#set` `apps/server/migrations/0063_room_authority_changes.sql`

**Tests** `apps/server/tests/room_details.rs` (metadata_and_voice_edits_preserve_authority_but_policy_changes_rotate_it)

**Evidence** Commit fcb411def (room_details.rs); migration 0063 and room_avatars.rs (ac7391e90, 2026-10-11) followed. brain/architecture/server.md, section Sync and real time.

**Revisit** If a new room setting affects who may read (retention, guest access).
