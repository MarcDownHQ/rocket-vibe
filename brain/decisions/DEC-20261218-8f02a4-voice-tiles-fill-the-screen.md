# DEC-20261218-8f02a4 Mobile call tiles share the whole screen

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in 2d7c7c64c.

**When** 2026-10-07

**What** The mobile voice screen cuts its whole area into rows and columns, choosing the column count whose cells give the largest picture with an aspect between 2:3 and 16:9, with a 10 px gap; the desktop keeps 16:9 tiles for its wide windows.

**Why** A phone held upright should stack two people and set four two by two instead of shrinking them into wide tiles.

**Where** `apps/mobile/lib/voiceGrid.ts#arrangeTiles` `apps/mobile/lib/voiceGrid.ts#TILE_GAP` `apps/desktop/crates/rv-gtk/src/tile_grid.rs`

**Tests** `apps/mobile/lib/voiceGrid.test.ts`

**Evidence** 2d7c7c64c (2026-10-07).

**Revisit** Revisit if mobile calls gain a speaker view or picture-in-picture layout.
