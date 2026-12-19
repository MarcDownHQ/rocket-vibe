# DEC-20261218-a247ad WhatsApp sessions stay stored as SessionStructure

**Kind** ADR

**Status** active

**Who** The maintainer decided to keep the engine and give it its Signal crate's interface first (2026-10-24); the implementing agent chose to keep the stored protobuf format when the engine moved onto rv-signal's own types (2026-10-25).

**When** 2026-10-25

**What** The engine calls `rv-signal`'s own types through `wacore::signal`, which keeps only the engine's storage; sessions stay stored as WhatsApp's protobuf `SessionStructure` and are converted to `rv-signal` state at each operation. The interim `wacore-signal` adapter crate is gone.

**Why** The engine's tests build partial sessions (no identity, no root key) that must load and stay valid until they encrypt, which `rv-signal`'s `SessionState` cannot hold; converting per operation keeps those tests meaningful and the stored state unchanged, so an existing WhatsApp link survives the update. Keeping the engine's interface first (about 2,000 call sites in 80 files) let the move happen piece by piece with the suite green.

**Where** `crates/rv-whatsapp/wacore/src/signal/protocol/session.rs` `crates/rv-whatsapp/wacore/src/signal/store/record_helpers.rs` `crates/rv-whatsapp/waproto/build_support/signal_storage.rs` `crates/rv-signal/src/session.rs#SessionState`

**Tests** `crates/rv-whatsapp/src/message/tests.rs` `crates/rv-whatsapp/src/handlers/call/identity_tests.rs` `.github/workflows/rv-whatsapp.yml`

**Evidence** Moved from brain/decisions.md, section 'WhatsApp in Rust: whatsapp-rust vendored, our own Signal (2026-10-23)', paragraphs dated 2026-10-24 and 2026-10-25. Commit 224d8d2db documents the engine on rv-signal's own API.

**Revisit** When the engine's tests no longer need partial sessions, or a storage migration is planned anyway.

**Alternatives** Rewrite all engine callers onto rv-signal at once; store rv-signal sessions and migrate existing links.

**Consequences** Each Signal operation pays a protobuf conversion; the storage schema follows WhatsApp's protobuf, not rv-signal's types.
