# DEC-20261218-76d1e0 A new admission replaces an old one only with explicit consent

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 0b2d92ef0).

**When** 2026-10-04

**What** Rejoining a group with a fresh key package and a targeted Welcome replaces the accepted admission only after a preview and the user's explicit consent; a roster change or an HTTP refusal never triggers it, temporary MLS deletion during the preview lives in a disposable snapshot, and the vault keeps its identity, pins and operation markers.

**Why** Silently swapping admissions would let a server push a device into a different group state than the one the user reviewed.

**Where** `crates/rv-crypto/src/groups/readmission.rs#preview_readmission` `crates/rv-crypto/src/groups/readmission.rs#accept_readmission`

**Tests** `crates/rv-crypto/src/groups/readmission_tests.rs` `crates/rv-crypto/src/groups/admission_tests.rs`

**Evidence** Commit 0b2d92ef0; crates/rv-crypto/READMISSION.md.

**Revisit** If automatic rejoin after a lost device becomes a product requirement.
