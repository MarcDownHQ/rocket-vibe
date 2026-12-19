# DEC-20261218-4d27aa The Vibez server holds only public, verifiable E2EE material

**Kind** ADR

**Status** active

**Who** Proposed by the implementing agent in RFC 0002; unknown who approved, implemented in commit 1dc501c8a.

**When** 2026-10-03

**What** The server keeps the device directory, key packages, signed MLS transitions and opaque ordered application messages, and checks them only with `rv-crypto-public` (signatures over `signing_bytes(domain, value)`, at most 4096 bytes of metadata, at most 128 members and 256 devices per group); it never links `rv-crypto`, never processes MLS private state, recovery secrets or plaintext, and recipients validate MLS, pins and policy themselves.

**Why** A compromised server must not be able to read or forge conversations; it may only refuse malformed or unsigned material and order what it accepts.

**Where** `apps/server/src/e2ee.rs#register` `apps/server/src/e2ee.rs#publish` `apps/server/src/e2ee.rs#directory` `apps/server/src/e2ee/groups.rs#submit` `apps/server/src/e2ee/groups/messages.rs#submit` `crates/rv-crypto-public/src/lib.rs#signing_bytes` `crates/rv-crypto-public/src/lib.rs#WIRE_LIMIT` `crates/rv-crypto-public/src/groups.rs#MAX_MEMBERS` `crates/rv-crypto-public/src/groups.rs#MAX_DEVICES` `crates/rv-crypto-public/Cargo.toml` `crates/rv-protocol/src/e2ee.rs`

**Tests** `apps/server/src/e2ee/tests.rs` `apps/server/src/e2ee/groups/tests.rs` `apps/server/src/e2ee/groups/application_tests.rs` `apps/server/src/e2ee/groups/roster_tests.rs` `apps/server/src/e2ee/groups/protected_worker_tests.rs` `crates/rv-crypto-public/tests/groups.rs` `crates/rv-protocol/tests/contract.rs`

**Evidence** docs/rfcs/0002-e2ee-native.md; commits 1dc501c8a (directory and key packages), 0dce55159 (signed group transitions), 88f9c4398 (opaque messages). brain/architecture/shared-crates.md, rv-crypto-public.

**Revisit** If server-side group policy enforcement (admins, roles inside MLS) is needed.

**Alternatives** A server that also validates MLS commits (it would need group state); a pure relay that verifies nothing (malformed data would reach every client).

**Consequences** The public crate is the trust boundary and its formats are versioned with committed vectors; the root workspace never depends on the private vault; group policy errors surface on the clients.
