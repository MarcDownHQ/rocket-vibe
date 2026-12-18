# DEC-20261218-7bf69f GTK refreshes only rooms a Vibez live batch touched

**Kind** Rule

**Status** active

**Who** The maintainer chose to measure first; the scope design is the implementing agent's (25b4f93fc).

**When** 2026-10-11

**What** Only a live batch is scoped (`StoreChange::Rooms`: its rooms plus rooms whose quote cards cite its messages); every other write still reloads everything, and the open room among the touched ones reloads whole. SwiftUI keeps a full resync.

**Why** The CI benchmark showed 80 whole-page reloads for a 60-message burst (20 ms median, debug), two in three for rooms not on screen; a scope that misses a case leaves a row late, never a message missing.

**Where** `apps/desktop/crates/rv-core/src/native/store.rs#StoreChange` `apps/desktop/crates/rv-core/src/provider.rs#ChatEvent` `apps/desktop/crates/rv-gtk/src/window.rs#ChatEvent.Rooms` `apps/desktop/macos/Sources/RocketVibeKit/Pending.swift`

**Tests** `apps/desktop/crates/rv-core/src/native/store.rs` (live_batches_name_the_rooms_they_touch_and_those_citing_them); `.github/workflows/native-server.yml` reload benchmark via `apps/desktop/scripts/native-reload-smoke.sh` and `apps/desktop/scripts/native-reload-summary.sh`

**Evidence** Moved from brain/decisions.md, section 'GTK Vibez refresh scope, 2026-10-11'. 25b4f93fc (2026-10-11), brain 361fc399a.

**Revisit** If the benchmark shows non-live writes dominating, or SwiftUI shows the same reload cost.
