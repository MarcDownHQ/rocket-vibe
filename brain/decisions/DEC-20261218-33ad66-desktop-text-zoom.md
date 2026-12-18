# DEC-20261218-33ad66 Ctrl (Cmd) with plus, minus and 0 zooms the text

**Kind** Rule

**Status** active

**Who** The maintainer requested it.

**When** 2026-10-17

**What** The desktop zooms text only, in a browser's steps (67 to 200 %) kept in one zoom file GTK and SwiftUI share; Ctrl + 0 resets it, so the rail's shortcuts stop at the ninth account; Android leaves it to the system font scale and the web app to the browser.

**Why** In a browser Ctrl + 0 resets the zoom and people try it there first, and a tenth account is rare.

**Where** `apps/desktop/crates/rv-core/src/zoom.rs#step`; `apps/desktop/crates/rv-core/src/server_rail.rs#shortcut_slot`.

**Tests** `apps/desktop/crates/rv-core/src/zoom.rs` unit tests.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Recorded in 0ad1e0578.

**Revisit** If people with more than nine accounts ask for a tenth shortcut.
