# DEC-20261218-d4cbaf Historical certificate validity is a receive policy only

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 451f05308).

**When** 2026-10-04

**What** A message signed while its author's certificate was valid stays readable after the certificate expires or is withdrawn, but sending and every fresh admission require a certificate valid now.

**Why** Old history must not become unreadable at each renewal, while a withdrawn device must not be able to post or be admitted again.

**Where** `crates/rv-crypto/src/groups/verification.rs#certificate` `crates/rv-crypto/src/groups/verification.rs#transition`

**Tests** `crates/rv-crypto/src/groups/incoming_tests.rs` `crates/rv-crypto/src/groups/admission_tests.rs`

**Evidence** Commit 451f05308; docs/rfcs/0002-e2ee-native.md, section Current validity and historical signatures.

**Revisit** If compromise of an old key must retroactively distrust its messages.
