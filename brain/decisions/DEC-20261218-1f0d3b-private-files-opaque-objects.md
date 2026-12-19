# DEC-20261218-1f0d3b Private files are opaque objects keyed in the message

**Kind** ADR

**Status** active

**Who** unknown, recorded in eec6c0929.

**When** 2026-10-06

**What** An encrypted room's file is uploaded as ciphertext of a known size through the ordinary upload routes; a fresh key per file travels inside the encrypted message, which completes the upload in its own transaction; sealing and opening are streamed in Rust on all three apps.

**Why** The server keeps its routes, quotas and Range downloads; access follows the room's members without a key exchange; no object is reachable without a message; native streaming avoids a JS polyfill.

**Where** `crates/rv-crypto/src/files.rs#object_size`; `crates/rv-crypto/src/files.rs#encode_key`; `apps/server/migrations/0048_e2ee_files.sql`; `apps/mobile/providers/vibez/privateFiles.ts`. `crates/rv-crypto-mobile/src/files.rs` (stateless sealing and opening streamed in Rust for Android and the web)

**Tests** `crates/rv-crypto/src/files/tests.rs`; `apps/mobile/providers/vibez/privateFiles.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Recorded in eec6c0929 (2026-10-06).

**Revisit** If file sharing outside the room's membership is needed.

**Alternatives** Per-file key exchange with recipients; server-side encryption.

**Consequences** Thumbnails and previews must be produced and encrypted by the sender.
