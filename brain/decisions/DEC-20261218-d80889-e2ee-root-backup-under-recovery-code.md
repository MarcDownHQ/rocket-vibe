# DEC-20261218-d80889 The account root is backed up under a recovery code, never MLS state

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commits 9cc6fd636 and ba4d67fd4).

**When** 2026-10-03

**What** The account's root identity is sealed under a 32-byte recovery code, published through a root-signed publication the server stores opaque, and restored on a fresh device to certify a new leaf; no MLS sending state is exported or restored, and the code crosses the mobile bridge only in the explicit display and input views.

**Why** Losing every device must not lose the account's identity, but restoring an old sending state would reuse keys and break MLS forward secrecy.

**Where** `crates/rv-crypto/src/identity/recovery.rs#RecoverySecret` `crates/rv-crypto/src/identity/recovery.rs#publish_backup` `crates/rv-crypto/src/account/recovery.rs#prepare_backup` `crates/rv-crypto-public/src/recovery.rs#Publication` `apps/server/src/e2ee/backups.rs#publish` `crates/rv-crypto-mobile/src/recovery.rs`

**Tests** `crates/rv-crypto/src/identity/recovery/tests.rs` `crates/rv-crypto/src/account/recovery/tests.rs` `crates/rv-crypto-public/tests/recovery.rs` `apps/server/src/e2ee/backups/tests.rs` `crates/rv-crypto-mobile/src/recovery/tests.rs`

**Evidence** Commits 9cc6fd636 (identity recovery, 2026-10-03), ba4d67fd4 ("persist signed root backups and fresh-device recovery", 2026-10-05); crates/rv-crypto/RECOVERY.md; docs/protocol/E2EE_ROOT_BACKUPS.md.

**Revisit** If social or multi-party recovery replaces the single code.
