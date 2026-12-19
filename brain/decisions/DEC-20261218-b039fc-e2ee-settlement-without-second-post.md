# DEC-20261218-b039fc E2EE sends settle by cancel or resume, never a second POST

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 2959999f4).

**When** 2026-10-04

**What** A prepared message, group transition or root backup is kept in the vault with its exact opaque body before HTTP; cancelling checkpoints the abandon decision before its network call, resuming after a restart replays that decision or the original intent, and the outbox is released only when the terminal receipt matches the original scope, operation, author device and signed fingerprint. A replay of a cancelled operation answers `crypto_group_cancelled` or `crypto_message_cancelled` rather than delivering it.

**Why** A crash between send and acknowledgement must neither encrypt the same document twice nor leave the group unsure whether a transition happened.

**Where** `apps/server/src/e2ee/groups/settlement.rs#cancelled` `apps/server/src/e2ee/groups/messages.rs#cancel` `apps/server/src/e2ee/backups.rs#cancel`

**Tests** `apps/server/src/e2ee/groups/settlement_tests.rs` `apps/server/src/e2ee/groups/group_settlement_tests.rs` `apps/server/src/e2ee/backups/settlement_tests.rs` `crates/rv-crypto/src/groups/settlement_tests.rs`

**Evidence** Commit 2959999f4; crates/rv-crypto/SETTLEMENT.md and GROUP_SETTLEMENT.md (state as of 4 October 2026); migrations 0041, 0042 and 0044 (cancellations).

**Revisit** If the server gains an idempotent replay that makes a second POST safe.
