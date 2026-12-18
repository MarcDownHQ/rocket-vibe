# DEC-20261218-3fc76d The browser's private state is sealed per scope and purged at sign-out

**Kind** Rule

**Status** active

**Who** unknown, implemented in c7a0f7c5f (vault) and 209924589 (purge on every sign-out, from the web hardening review).

**When** 2026-10-09

**What** The crypto worker's whole private snapshot is sealed with a non-extractable WebCrypto key in its own IndexedDB (`vibez-private`), one scope per origin, instance, data epoch, user and device, written under the cross-tab lock `vibez-crypto:<scope>` with a durable revision check; every sign-out path deletes the account's scopes under that lock once the tab's private chat closed, and startup sweeps the scopes no saved account owns, skipping one another tab holds.

**Why** Browser storage has no OS keystore: a non-extractable key and per-scope deletion keep one account's private history from outliving its sign-out or reaching the next account.

**Where** `apps/web/src/crypto/vault.ts#purgeVaults` `apps/web/src/crypto/vault.ts#sweepVaults` `apps/web/src/crypto/vault.ts#vaultLock`

**Tests** `apps/web/tests/vault-purge.test.ts` `apps/web/tests/crypto-storage.mjs`

**Evidence** c7a0f7c5f (2026-10-09) added the vault; 209924589 (2026-11-30, fix/web-hardening) purged it on every sign-out; brain/architecture/web-client.md, 'State and transport'.

**Revisit** If browsers offer a keystore-backed anti-rollback anchor, or the scope tuple changes.
