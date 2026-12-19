# DEC-20261218-c7f614 A connected Teams account keeps my status online by default

**Kind** Rule

**Status** active

**Who** The maintainer decided it (user decision 2026-11-06); the implementing agent chose the storage.

**When** 2026-11-06

**What** "Keep my status online" is a per-account choice stored on the device, on by default: a Teams account connected here, open or in the background, holds my presence online as Teams' own clients do. On the desktop the accounts that turned it off are listed in `<config>/presence-not-kept`, one account key per line, shared by GTK and SwiftUI; mobile keeps the same per-server setting and applies it to the Teams provider as it starts.

**Why** Teams marks a user away when no official client refreshes the presence, so a user reading Teams only through this app would look absent to colleagues.

**Where** `apps/desktop/crates/rv-core/src/keep_online.rs#kept` `apps/mobile/lib/keepOnline.ts#keptOnline` `apps/mobile/lib/keepOnline.ts#applyKeptOnline`

**Tests** `apps/desktop/crates/rv-core/src/keep_online.rs` (inline unit tests, run by `.github/workflows/desktop.yml`) `.github/workflows/mobile.yml` type-checks the mobile setting, which has no dedicated test

**Evidence** User decision dated 2026-11-06 in the desktop module doc; implemented in 8fabd1585 (desktop) and 022836dbc (mobile, 2026-11-06). No integration test drives a real Teams presence.

**Revisit** When another provider marks idle users away the same way, extend the choice to it; or if Teams exposes a presence API that keeps a status without activity reports.
