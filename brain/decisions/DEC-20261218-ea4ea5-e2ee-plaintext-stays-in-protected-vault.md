# DEC-20261218-ea4ea5 Encrypted rooms' plaintext never enters ordinary SQLite

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commits 220ffc539 and fbe6e8b1c).

**When** 2026-10-04

**What** Drafts typed in an encrypted room stay in the protected installation, scoped to the current admission and membership grant, and the bridges hand the apps transient render documents only; the journal, drafts, ratchets and original ciphertexts stay in the protected provider and no ordinary app database stores them.

**Why** The apps' ordinary SQLite stores are unencrypted caches and backups; plaintext there would undo the encryption at rest.

**Where** `crates/rv-crypto/src/groups/drafts.rs#set_draft` `crates/rv-crypto/src/groups/drafts.rs#draft` `crates/rv-crypto-mobile/src/conversations.rs`

**Tests** `crates/rv-crypto/src/groups/draft_tests.rs`

**Evidence** Commits 220ffc539 (protected drafts) and fbe6e8b1c (mobile conversations bridge).

**Revisit** If an app needs an encrypted-room search index outside the vault.
