# DEC-20261218-f24bd1 Voice wire changes are additive optional fields

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in 0e738bb9c.

**When** 2026-10-06

**What** A call's outcome rides on the optional `Message.call` field and voice state on optional live fields; voice adds no new `SystemMessage`, `Change` or `RoomKind` variant.

**Why** Older clients reject a whole batch on an unknown enum variant, so a new variant would break sync for them; an absent optional field is ignored.

**Where** `crates/rv-protocol/src/lib.rs#Message.call` `crates/rv-protocol/src/voice.rs#CallSummary` `crates/rv-protocol/src/live.rs#voice`

**Tests** `apps/server/tests/voice.rs` (direct_calls_ring_and_their_row_carries_the_outcome, voice_flag_follows_settings_and_old_commands_keep_it)

**Evidence** Moved from brain/decisions.md, section 'Voice'. 0e738bb9c (2026-10-06).

**Revisit** When every supported client tolerates unknown variants, or at a protocol major version.
