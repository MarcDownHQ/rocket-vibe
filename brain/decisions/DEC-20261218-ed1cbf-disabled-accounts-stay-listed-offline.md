# DEC-20261218-ed1cbf A disabled account stays on the rail with its data but is not connected

**Kind** Rule

**Status** active

**Who** The maintainer decided the behaviour (user decision 2026-11-06); the implementing agent chose the storage of each app.

**When** 2026-11-06

**What** Disabling an account from the server rail's menu keeps its tile (dimmed, after the enabled ones), its credentials and its stored messages, but runs no session, background sync, notification, ring or presence for it and does not open it; enabling it again asks for no credentials, and nothing is sent to the server. The state is a device preference: on the desktop `<config>/disabled-accounts`, one account key per line, shared by GTK and SwiftUI; on mobile a set of hosts in SecureStore.

**Why** Signing out to silence an account would throw away its credentials and history, and muting still keeps it connected, so a dormant account needs a local state that costs nothing and comes back with one click.

**Where** `apps/desktop/crates/rv-core/src/account_disable.rs#is_disabled` `apps/desktop/crates/rv-core/src/account_disable.rs#retain` `apps/mobile/lib/disabledServers.ts#readDisabled` `apps/mobile/lib/disabledServers.ts#disabledLast` `apps/mobile/ui/disabledServerStore.ts#setServerDisabled`

**Tests** `apps/desktop/crates/rv-core/src/account_disable.rs` (inline unit tests, run by `.github/workflows/desktop.yml`) `apps/mobile/lib/disabledServers.test.ts`

**Evidence** User decision dated 2026-11-06 in the desktop module doc, in `apps/mobile/lib/disabledServers.ts` and in `brain/features/login-and-servers.md`; implemented in 7587e2432 (desktop) and 5bfc52547 (mobile, 2026-11-06), test 8b9e75a80. Muting is the separate record "Muting a server is local and whole-account".

**Revisit** When accounts sync their settings across devices, decide whether a disabled state travels; or if disabled accounts should still receive push.
