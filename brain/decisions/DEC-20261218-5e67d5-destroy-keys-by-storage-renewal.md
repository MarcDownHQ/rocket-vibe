# DEC-20261218-5e67d5 Old keys are destroyed by renewing the storage key

**Kind** Rule

**Status** active

**Who** unknown, recorded in 09e2ae636.

**When** 2026-10-06

**What** Old private keys are destroyed by replacing the storage key that opens the archive, re-sealing blocks with their original digest inside and keeping the keystore record's next key so every crash is recoverable; the recoverable history keeps its own keys.

**Why** Erasure cannot be trusted on flash, in the WAL or in backups, while replacing the only key that opens them can; keeping digests stable leaves nested references unchanged.

**Where** `crates/rv-crypto/src/account/storage.rs#renew_storage`; `crates/rv-crypto/src/vault.rs`. `apps/desktop/crates/rv-ffi/src/native_crypto/storage.rs` `apps/desktop/crates/rv-gtk/src/native_crypto/storage.rs` `apps/desktop/crates/rv-core/src/native/crypto/enrollment/storage.rs`; `apps/mobile/providers/vibez/cryptoStorageKey.ts` `crates/rv-crypto/src/vault/blobs.rs#Reference` `crates/rv-crypto-mobile/src/storage.rs` (the bridge exposing when the key was renewed and renewing it, no key crossing)

**Tests** `crates/rv-crypto/src/vault/tests.rs`; `crates/rv-crypto/src/vault/blobs/tests.rs`; `apps/mobile/providers/vibez/cryptoStorageKey.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Recorded in 09e2ae636 (2026-10-06).

**Revisit** If the platform keystore offers verifiable deletion.
