# DEC-20261218-f1a34f Voice tiles fill the grid at 16:9 and never scroll

**Kind** Rule

**Status** active

**Who** unknown, implemented in af08d95a3.

**When** 2026-10-07

**What** The voice page lays its people out as 16:9 tiles sharing all the room the grid has, picking the column count whose tiles come out largest, the last row centred, never scrolling; a tile never shrinks below its content's minimum, and the grid clips instead.

**Why** Everyone in a call should be visible at once and as large as possible, as in the call apps people already use; a scrolling call grid hides speakers.

**Where** `apps/desktop/crates/rv-desktop/src/voice.rs#arrange` `apps/desktop/crates/rv-gtk/src/tile_grid.rs`

**Tests** `apps/desktop/crates/rv-desktop/src/voice.rs`

**Evidence** Commit af08d95a3 (2026-10-07, call controls, tiles and share picker). Inline tests of the column choice in tile_grid.rs.

**Revisit** If calls regularly exceed the number of tiles that stay readable, which would need paging or a speaker view.
