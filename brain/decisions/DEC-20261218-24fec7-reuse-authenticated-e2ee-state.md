# DEC-20261218-24fec7 Reuse authenticated E2EE state while its bytes are unchanged

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent after profiling (branch perf/e2ee-engine).

**When** 2026-10-24

**What** The vault keeps the last checked document per scope keyed on the sealed row bytes, the key and the checkpoint; proofs and the message ledger remember a successful verification by digest of their inputs; the web worker restores only a different envelope and seals only a reported change. Every operation still reads the sealed row and checks it against the protected checkpoint, and gets a fresh MLS provider.

**Why** A private send cost about 16 engine calls, each decrypting and parsing the vault a dozen times and re-verifying every cached proof, so time grew with history (the e2ee browser suite took an hour). Reusing only byte-identical authenticated state trusts nothing new: different bytes, keys or times are verified in full. Native actions went from about 80 ms to 13 ms on a 60-message room.

**Where** `crates/rv-crypto/src/vault/cache.rs` `crates/rv-crypto/src/vault.rs` `crates/rv-crypto/src/groups/messages.rs#VERIFIED` `crates/rv-crypto-web/src/lib.rs` `apps/web/src/crypto/worker.ts`

**Tests** `crates/rv-crypto/src/vault/tests.rs` `crates/rv-crypto/src/groups/message_tests.rs` `apps/web/tests/e2ee.mjs`

**Evidence** Moved from brain/decisions.md, section 'Authenticated E2EE state is reused, never re-derived, while its bytes are unchanged (2026-10-24)'. Commit 6070d8026.

**Revisit** If keeping the last decrypted document in process memory between operations becomes unacceptable for the threat model.
