# DEC-20261218-c3bc15 Sensitive Vibez changes need a recent authentication

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 4c4374ace).

**When** 2026-10-01

**What** Bots, workflows, encryption backups, email and session changes require a login under 15 minutes old or a reauthentication grant on the existing session family, else 403 `reauthentication_required`; a reauthentication creates no new bearer or device, and a replay of an already accepted operation answers its receipt before this check.

**Why** A stolen or unattended session must not be enough to take over an account's recovery paths, and a client retrying an accepted change must not be told it failed.

**Where** `apps/server/src/reauthentication.rs#begin` `apps/server/src/reauthentication.rs#finish` `apps/server/src/factors.rs#recently_authenticated`

**Tests** `apps/server/tests/factors.rs` (reauthentication_rechecks_session_expiry_after_waiting_for_device_lock, reauthentication_pruned_receipts_never_refresh_an_old_password_operation)

**Evidence** Commit 4c4374ace (reauthentication.rs). brain/architecture/server.md, section Accounts and sessions.

**Revisit** If the 15-minute window proves too short for the setup flows, or passkeys replace passwords.
