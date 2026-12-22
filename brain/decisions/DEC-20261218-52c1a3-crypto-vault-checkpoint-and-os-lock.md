# DEC-20261218-52c1a3 The crypto vault is checkpointed in the keychain and opened under a lock

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 845ef86d1).

**When** 2026-10-03

**What** Every vault transaction returns a checkpoint (revision, SHA-256 of the sealed row) the caller stores in the OS keychain before using the result, and opening refuses a database older than its checkpoint; `protected::Manager` runs the whole operation on an owned worker under an OS lock (a concurrent opener gets `crypto_storage_busy`). In the browser the vault is a virtual SQLite snapshot sealed by the page with a non-extractable WebCrypto key under a Web Lock; on Android the keystore is the app's `ProtectedKeystore`.

**Why** Restoring an old copy of the vault would replay used keys; two processes writing at once, or a cancelled task detaching a write from its lease, would corrupt it.

**Where** `crates/rv-crypto/src/protected.rs#Manager` `crates/rv-crypto/src/protected.rs#Storage` `crates/rv-crypto/src/browser.rs#Database` `crates/rv-crypto-mobile/src/lib.rs#ProtectedKeystore` `crates/rv-crypto/examples/protected_smoke.rs`

**Tests** `crates/rv-crypto/src/protected/tests.rs` `crates/rv-crypto/scripts/keystore-smoke.sh` (a real Secret Service restart on Linux CI)

**Evidence** Commits 845ef86d1 (protected.rs, protected_smoke, keystore-smoke.sh), c7a0f7c5f (browser.rs), 0d17cdcb7 (Android Keystore bridge); crates/rv-crypto/README.md; brain/architecture/shared-crates.md, rv-crypto.

**Revisit** If a platform lacks a keychain that can hold the checkpoint.
