# DEC-20261218-6916cc The Vibez operator CLI is trusted, audited and idempotent

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit ff4a75f92).

**When** 2026-10-03

**What** The operator acts through `vibez` subcommands on the database, never through an HTTP admin bypass into private rooms; each command takes an `--operation-id` so a retry returns its first receipt, is written to an audit that keeps secrets out, and operator recovery changes login credentials only, preserving the account and its data. Test benches seed through the same CLI.

**Why** Whoever holds the database is trusted anyway, but the HTTP surface must not grow a path that reads private conversations, and a retried script must not apply a policy twice.

**Where** `apps/server/src/operator.rs#apply` `apps/server/src/operator.rs#audit` `apps/server/src/recovery.rs#issue` `apps/server/scripts/seed-test-emoji.sh`

**Tests** `apps/server/tests/operator.rs` (room_commands_are_idempotent_revision_checked_and_delivered_to_existing_clients, existing_operator_secrets_stay_out_of_the_atomic_audit_and_epoch_replay) `apps/server/tests/recovery.rs`

**Evidence** Commits ff4a75f92 (operator.rs), f9e4e8bf9 (recovery.rs), 44f935a56 (seed-test-emoji.sh). brain/architecture/server.md, section Process.

**Revisit** If operators need a remote administration API.
