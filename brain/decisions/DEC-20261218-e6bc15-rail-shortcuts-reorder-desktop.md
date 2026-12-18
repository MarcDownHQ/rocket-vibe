# DEC-20261218-e6bc15 Rail digit shortcuts and reordering are desktop only

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-13

**What** On GTK and SwiftUI Ctrl (Cmd) + 1 to 9 opens the rail's first nine accounts and dragging a tile onto another reorders the rail, both following one shared `server-rail-order` file; GTK matches the physical key; mobile keeps insertion order without shortcuts and the web app has no rail.

**Why** It is the browser-tab convention; one shared order file makes the digit name the tile where it stands; on AZERTY digits need Shift, so a symbol match would never fire.

**Where** `apps/desktop/crates/rv-core/src/server_rail.rs#shortcut_slot`; `apps/desktop/crates/rv-core/src/server_rail.rs#reordered`; `apps/desktop/crates/rv-gtk/src/window.rs`; `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`.

**Tests** `apps/desktop/crates/rv-core/src/server_rail.rs` unit tests (digits_open_the_first_nine_accounts, a_dropped_account_takes_the_place_of_its_target).

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Recorded in f772b3a01; Ctrl + 0 left the rail on 2026-10-17 for the text zoom.

**Revisit** If mobile gets a hardware-keyboard mode or the web app gets a rail.
