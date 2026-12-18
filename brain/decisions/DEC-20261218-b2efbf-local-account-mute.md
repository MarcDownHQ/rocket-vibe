# DEC-20261218-b2efbf Muting a server is local and whole-account

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-13

**What** The rail tile menu on GTK and SwiftUI mutes, unmutes or logs out an account; a mute sends nothing to the server, keeps the account syncing, and silences everything that draws attention (notification, ring of another account, rail dot, badge); logging out from the rail asks first.

**Why** Muting on this computer must not stop the account's other devices; syncing on keeps nothing missed when the mute ends; logging out also deletes the account's stored messages.

**Where** `apps/desktop/crates/rv-core/src/account_mute.rs#mute`; `apps/desktop/crates/rv-core/src/account_mute.rs#muted`; `apps/desktop/crates/rv-gtk/src/rail.rs`; `apps/desktop/crates/rv-ffi/src/account_menu.rs`.

**Tests** `apps/desktop/crates/rv-core/src/account_mute.rs` unit tests.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Implemented in 7f43feee8, recorded in 67f1eb30d. The mobile rail keeps its long press for administration.

**Revisit** If people want a server-side mute shared across devices.
