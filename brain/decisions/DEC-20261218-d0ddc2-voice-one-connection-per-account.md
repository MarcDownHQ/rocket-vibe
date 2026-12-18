# DEC-20261218-d0ddc2 One voice connection per account

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in 0e738bb9c.

**When** 2026-10-06

**What** The LiveKit identity is the account id and `voice_sessions` is keyed by user, so joining a call elsewhere (another room or device) moves the account's single connection and the old one is evicted.

**Why** One person should be in one call at a time, like Discord; a per-account identity lets the SFU itself enforce it.

**Where** `apps/server/migrations/0049_voice.sql` `apps/server/src/voice.rs#evict` `apps/desktop/crates/rv-core/src/voice.rs#VoiceController`

**Tests** `apps/server/tests/voice.rs` (joining_another_room_moves_the_account_and_read_only_rooms_listen); `apps/desktop/crates/rv-core/tests/voice.rs` (joining_elsewhere_ends_as_moved_to_another_device)

**Evidence** Moved from brain/decisions.md, section 'Voice'. 0e738bb9c (2026-10-06).

**Revisit** If multi-device presence in one call (e.g. phone as camera) is wanted.
