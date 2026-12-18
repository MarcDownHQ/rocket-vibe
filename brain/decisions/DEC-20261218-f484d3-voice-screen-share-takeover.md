# DEC-20261218-f484d3 A new screen share replaces the current one

**Kind** Rule

**Status** active

**Who** Not recorded; implemented with the desktop video work (b687bd495).

**When** 2026-10-07

**What** One screen share per room: a new share takes the claim and the server revokes the previous sharer's screen source at the SFU, whose client stops by itself.

**Why** Switching who presents takes one click rather than asking the presenter to stop first.

**Where** `apps/server/src/voice.rs#share` `apps/server/src/livekit.rs#sources`

**Tests** `apps/server/tests/voice.rs` (one_screen_share_per_room_and_the_sfu_follows_the_claim)

**Evidence** Moved from brain/decisions.md, section 'Voice'. Brain 35cfe4147 (2026-10-07).

**Revisit** If rooms need several simultaneous shares.
