# DEC-20261229-413476 Message hover

**Kind** Rule

**Status** active

**Who** The maintainer requested a visible link between a message and its actions. The implementation uses a low-opacity violet tint and preserves the stronger jump highlight.

**When** 2026-12-29

**What** Tint the individual message under the pointer, including its action button. Keep the existing row geometry, post cards and stronger highlight for a message reached by a jump.

**Why** A short message can sit far from its action button, particularly when several consecutive lines share one author. Showing the button alone leaves its target ambiguous.

**Where** `apps/desktop/crates/rv-gpui/src/rows.rs#message`, `apps/desktop/crates/rv-gtk/src/style.rs#CSS`, `apps/desktop/macos/Sources/RocketVibe/RoomView.swift#MessageRow`, `apps/web/src/gtk.css`

**Tests** `apps/web/tests/conversation-parity.mjs`, `apps/desktop/crates/rv-gpui/src/smoke/gallery.rs`

**Evidence** A grouped continuation and the preceding message each have their own action menu. Hovering the second button must highlight only the continuation without moving either row.

**Revisit** If actions move into a dedicated selection mode or the theme palette changes.
