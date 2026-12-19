# DEC-20261218-5b7f20 Room list filtering ranks like the desktop switcher

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in 817f10136.

**When** 2026-10-10

**What** Filtering the room list by name ranks a name starting with the query first, then one with a word starting with it, then one containing it, ignoring case and accents, ties by latest activity; an empty query keeps every room by latest activity.

**Why** The same query must find the same room first in every app; the rule is ported from `rv_core::rooms::switcher_matches`.

**Where** `apps/mobile/lib/roomFilter.ts#filterRooms` `apps/desktop/crates/rv-core/src/rooms.rs#switcher_matches`

**Tests** `apps/mobile/lib/roomFilter.test.ts` `apps/desktop/crates/rv-core/src/rooms.rs`

**Evidence** 817f10136 (2026-10-10).

**Revisit** Revisit when the desktop switcher changes its ranking.
