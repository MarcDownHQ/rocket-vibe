# DEC-20261218-ace830 Every public E2EE format has a vector verified by an independent implementation

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 654d5ac51).

**When** 2026-10-03

**What** Each public format (identity certificate, enrollment, group transition, archive document, history share, history backup, root backup publication, private file) has a committed vector written by a Rust example or `sign-vectors.mjs` from public fixture seeds, and the public ones are re-verified by Node/OpenSSL scripts written independently of the Rust code; the server gate and the Linux crypto job run them, and the Rust tests decode the identity and enrollment vectors.

**Why** A format both written and read by the same code can be wrong in a way its own tests cannot see; an independent reader catches framing and domain mistakes before another client depends on them.

**Where** `crates/rv-crypto-public/fixtures/*.json` `crates/rv-crypto/fixtures/*.json` `crates/rv-crypto-public/scripts/*.mjs` `crates/rv-crypto/scripts/verify-identity-vector.mjs` `crates/rv-crypto/examples/identity_vector.rs` `crates/rv-crypto/examples/enrollment_vector.rs` `crates/rv-crypto-public/examples/group_vector.rs`

**Tests** `apps/server/scripts/check.sh` `.github/workflows/native-server.yml` `crates/rv-crypto/src/identity/tests.rs` `crates/rv-crypto/src/identity/enrollment/tests.rs`

**Evidence** Commits 654d5ac51 (identity vector), 6d30d7ebb (enrollment), 0dce55159 (group transition), 170467b5e (archive), 39dd0add5 (history share), a0e464309 (history backup, shared Node primitives), ba4d67fd4 (root backup), 1144ef60b (file). verify-identity-vector.mjs is not run by CI; the identity vector is checked by the Rust tests.

**Revisit** When a format gets a v2, add its vector alongside v1.
