# DEC-20261218-76c0a2 Native E2EE is MLS through OpenMLS in one shared Rust engine

**Kind** ADR

**Status** active

**Who** Proposed by the implementing agent in RFC 0002 (answering RFC 0001 section 13); the capability was activated by default on 6 October 2026. Who approved the choice is not recorded.

**When** 2026-10-03

**What** Vibez end-to-end encryption is MLS 1.0 (RFC 9420), single suite MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519, delegated to OpenMLS 0.9.0 with its RustCrypto provider, XChaCha20-Poly1305 and Ed25519, all pinned exactly; one client engine, `crates/rv-crypto`, holds accounts, groups, messages and the vault, linked by the desktop and reached by Android and the browser through thin bridges. No primitive, ratchet or group exchange is reimplemented.

**Why** Two native implementations would diverge on the most security-sensitive code; a standard with a maintained library is reviewable, while a home-made scheme is not.

**Where** `crates/rv-crypto/src/lib.rs` `crates/rv-crypto/src/groups/changes.rs#prepare_change` `crates/rv-crypto/src/groups/incoming.rs#accept_commit` `crates/rv-crypto/src/groups/wire.rs#from_wire`

**Tests** `crates/rv-crypto/src/groups/tests.rs` `crates/rv-crypto/src/groups/changes_tests.rs` `crates/rv-crypto/src/groups/incoming_tests.rs` `crates/rv-crypto/src/groups/wire_tests.rs` `.github/workflows/native-server.yml`

**Evidence** docs/rfcs/0002-e2ee-native.md (dated 3 October 2026, Working decision and Activation sections); commits f34e91e2f (RFC and isolated MLS spike), fdaaf3392 (rv-crypto lib.rs), dd0a635de, 25f0d3850 and f8051146f (group changes, incoming commits, HTTP boundary).

**Revisit** After the independent review, or when OpenMLS ships a release that changes its storage or API.

**Alternatives** Extend Rocket.Chat's `rc.v1`/`rc.v2` scheme (kept only as a compatibility reader); a Signal-style pairwise protocol per room; separate Kotlin and Rust engines.

**Consequences** Every platform needs a Rust build (UniFFI cdylib, wasm); crypto dependency bumps are exact-pin decisions; the library's existence is not an audit of the integration, and the independent review of RFC 0002 step 6 remains open.
