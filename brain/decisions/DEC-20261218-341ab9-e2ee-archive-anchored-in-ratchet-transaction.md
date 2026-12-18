# DEC-20261218-341ab9 Decrypted messages are archived with their proof in the ratchet's transaction

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit fefd0cf9a).

**When** 2026-10-05

**What** A decrypted document is archived with its original proof in the same protected transaction that advances the MLS ratchet; a separate journal index admits only documents from verified journal pages (my own echo alone cannot publish one), and possessing or decrypting an archive document grants no admission or sharing.

**Why** The ratchet deletes the key once used: archiving later could lose a message forever, and an index fed by unverified echoes could show a message the group never accepted.

**Where** `crates/rv-crypto/src/archive.rs#seal` `crates/rv-crypto/src/archive.rs#open` `crates/rv-crypto/src/groups/archive.rs#observed_archive` `crates/rv-crypto/src/groups/archive/journal.rs`

**Tests** `crates/rv-crypto/src/archive/tests.rs` `crates/rv-crypto/src/groups/archive_tests.rs`

**Evidence** Commits 170467b5e (archive primitives and vector), fefd0cf9a (observed archive), d6012aab1 (journal index); crates/rv-crypto/JOURNAL.md; docs/protocol/E2EE_ARCHIVE.md.

**Revisit** If archives must be shareable between accounts.
