# DEC-20261218-e96208 rv-signal is a clean-room Signal implementation

**Kind** ADR

**Status** active

**Who** The maintainer decided the Signal layer must not come from the AGPL library. Implementing agents wrote `rv-signal` and an independent agent built the black-box oracle.

**When** 2026-10-23

**What** `crates/rv-signal` implements X3DH, Double Ratchet, XEdDSA and sender keys clean room from Signal's public-domain specifications, WhatsApp's security whitepaper and the MIT whatspec protobuf schema; every constant no specification fixes (KDF labels, version byte, 8-byte MAC, key split order) is checked by interoperability tests against the AGPL library driven only as a black box through an oracle that is never committed, CI replaying recorded runs.

**Why** whatsapp-rust's Signal crate is Signal's AGPL-3.0 code under a false MIT label; reading or porting it would contaminate the repository, yet WhatsApp interoperability depends on unspecified protocol facts that must be proven rather than guessed.

**Where** `crates/rv-signal/src/**` `crates/rv-signal/Cargo.toml` `crates/rv-signal/Cargo.lock` `crates/rv-whatsapp/wacore/src/signal/mod.rs`

**Tests** `crates/rv-signal/tests/oracle.rs` `crates/rv-signal/tests/vectors.rs` `crates/rv-signal/tests/vectors/*.json` `.github/workflows/rv-signal.yml`

**Evidence** Moved from brain/decisions.md, section 'WhatsApp in Rust: whatsapp-rust vendored, our own Signal (2026-10-23)'. Commits 4264bbfda (rv-signal from the specifications), f2e595d26 (interoperability with an independent implementation). Audit of whatsapp-rust commit d73c3cc1: 31 files keep the AGPL header.

**Revisit** If Signal or WhatsApp changes a protocol constant the oracle vectors pin, or Signal relicenses its library.

**Alternatives** Vendor the AGPL `wacore/libsignal`; link Signal's official libsignal (AGPL) as a dependency; port another Signal implementation.

**Consequences** Interop is proven only against recorded oracle runs in CI; regenerating vectors needs the separate, uncommitted oracle. Each provider keeps its own crate (`rv-signal`, `rv-whatsapp`, `rv-slack`, `rv-teams`).
