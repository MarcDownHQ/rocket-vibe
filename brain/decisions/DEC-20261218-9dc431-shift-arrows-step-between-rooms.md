# DEC-20261218-9dc431 Shift+Up and Shift+Down step to the previous or next room

**Kind** Rule

**Status** active

**Who** The maintainer requested the shortcut; the folded-section and text-field rules were the implementing agent's choice, implemented in 6148cbf5b (desktop) and 8d8ef2d44 (web).

**When** 2026-11-06

**What** On GTK, SwiftUI and the web, Shift+Up or Shift+Down opens the room before or after the open one in the list's order, sections included and rooms of folded sections skipped, stopping at either end (none open: the first or the last room); inside a text field holding text the keys keep selecting text. Android has no hardware-keyboard navigation (n/a).

**Why** Moving through rooms without the mouse, while never stealing Shift+arrow selection from a draft.

**Where** `apps/desktop/crates/rv-core/src/rooms.rs#step` `apps/web/src/room-step.ts#stepRoom` `apps/web/src/room-step.ts#editingText`

**Tests** `apps/web/tests/room-step.test.ts` `.github/workflows/desktop.yml`

**Evidence** User request dated 2026-11-06 in brain/parity.md and brain/features/room-list.md; 6148cbf5b and 8d8ef2d44 (2026-11-06, feature/rail-disable-and-nav).

**Revisit** If Android gains hardware-keyboard navigation, or the list order changes (pinned or unread-first sorting).
