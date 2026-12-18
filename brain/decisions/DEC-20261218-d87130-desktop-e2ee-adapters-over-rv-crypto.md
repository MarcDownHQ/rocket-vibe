# DEC-20261218-d87130 The desktop's Vibez E2EE is a thin adapter over the shared rv-crypto ceremonies

**Kind** Rule

**Status** active

**Who** unknown, implemented by the implementing agent in 60e72f4ab, 28776ff06, ee3f71700, bd3ae2ecc, 993db769f, d8d8e9a83 and c5ab03f4b.

**When** 2026-10-04

**What** rv-core binds MLS access to the existing native session (no second credential) and runs identity, device, peer review, room roster, root backup and recovery, device withdrawal and history backup through the protected steps of `rv_crypto`, which Android shares; the adapter owns only the session and viewer lifecycle, lets only public roster observations and fingerprints leave Rust, never writes plaintext into the ordinary SQLite projection, and a directory lookup never grants trust, device approval or MLS admission.

**Why** One audited implementation of each ceremony on every platform keeps the apps from diverging on a security property, and keeping plaintext and private state inside the crypto boundary means the ordinary cache, logs and UI bindings cannot leak it.

**Where** `apps/desktop/crates/rv-core/src/native/crypto.rs#Registry` `apps/desktop/crates/rv-core/src/native/crypto/enrollment.rs` `apps/desktop/crates/rv-core/src/native/crypto/enrollment/peers.rs#Trust` `apps/desktop/crates/rv-core/src/native/crypto/enrollment/rooms.rs` `apps/desktop/crates/rv-core/src/native/crypto/enrollment/recovery.rs#prepare_backup` `apps/desktop/crates/rv-core/src/native/crypto/enrollment/revocations.rs#withdraw_device` `apps/desktop/crates/rv-core/src/native/crypto/enrollment/history_backup.rs#prepare_history_backup`

**Tests** `apps/desktop/crates/rv-core/tests/native_crypto.rs` `apps/desktop/crates/rv-core/tests/native_crypto/recovery.rs` `apps/desktop/crates/rv-core/tests/native_crypto/recovery_restore.rs` `apps/desktop/crates/rv-core/tests/native_crypto/revocations.rs` `apps/desktop/crates/rv-core/tests/native_crypto/history_backup.rs`

**Evidence** 60e72f4ab (bind native crypto to the session, 2026-10-04), 28776ff06 (identity and device association), ee3f71700 (peer verification), bd3ae2ecc (encrypted group review), 993db769f (root backups, 2026-10-05), d8d8e9a83 (device withdrawal), c5ab03f4b (history backup worker). The protocols are specified in `docs/protocol/E2EE_*.md`; who chose the adapter split is not recorded.

**Revisit** When rv-ffi exposes rv-crypto to SwiftUI directly, check whether rv-core still needs to mediate these ceremonies.
