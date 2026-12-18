# DEC-20261218-644cc4 History is backed up per period under its own rvh1 code (path B)

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 20e9f72c1).

**When** 2026-10-05

**What** An account may enable a history key generation behind its own `rvh1-` code, distinct from the root recovery code; the key package is sealed under that code and published with a device-signed compare-and-swap, and each device uploads its verified journal archive per period under the account history key; a device that knows the code imports those periods.

**Why** Losing all devices should not lose history either, while one code must not unlock both the identity and the archive.

**Where** `crates/rv-crypto/src/history_backup.rs#HistoryCode` `crates/rv-crypto/src/history_backup.rs#HistoryKey` `crates/rv-crypto/src/account/history_backup.rs#prepare_history_backup` `crates/rv-crypto/src/groups/history_backup.rs#history_backup_page` `crates/rv-crypto-public/src/history_backup.rs#PUBLICATION_DOMAIN` `apps/server/src/e2ee/history_backup.rs#publish` `apps/server/src/e2ee/history_backup.rs#periods` `crates/rv-crypto-mobile/src/history_backup.rs`

**Tests** `crates/rv-crypto/src/history_backup/tests.rs` `crates/rv-crypto/src/account/history_backup/tests.rs` `crates/rv-crypto/src/groups/history_backup_tests.rs` `apps/server/src/e2ee/history_backup/tests.rs` `crates/rv-crypto-mobile/src/history_backup/tests.rs`

**Evidence** Commits 20e9f72c1 ("history key, rvh1 code and its publication ceremony (path B)"), 9e723b4a6 (server), 47adcbea0 (groups side), 43f71ed3d (mobile bridge); docs/protocol/E2EE_HISTORY_BACKUP.md.

**Revisit** If history backup should be on by default or tied to the root recovery code.
