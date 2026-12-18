# DEC-20261218-00aa41 rv-client bounds every body and follows no redirect

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent with the server bootstrap (commit 7a3fa5b4d), crypto bounds in f8051146f.

**When** 2026-09-30

**What** `NativeClient` accepts only an `http(s)` base URL with no user info, query or fragment, uses a 15 s timeout and no redirects, and bounds every response before JSON parsing (snapshot pages 1 MiB, crypto routes 4 MiB, relayed images 2 MiB), chunked bodies and error responses included; it depends only on reqwest with rustls, rv-protocol and serde, no UI, SQLite or keychain, and forbids unsafe code.

**Why** A hostile or misconfigured server must not exhaust a client's memory or bounce its bearer token to another host, and one small client is reusable by the desktop core, the crypto worker and the server's tests.

**Where** `crates/rv-client/src/lib.rs#NativeClient` `crates/rv-client/src/lib.rs#crypto_json` `crates/rv-client/Cargo.toml`

**Tests** `crates/rv-client/src/crypto_tests.rs` (oversized_content_length_is_refused_before_reading_or_parsing_body) `apps/server/tests/native_client.rs` (rust_snapshot_bounds_chunked_wire_bodies_before_json_decoding)

**Evidence** Commits 7a3fa5b4d and f8051146f ("validate native HTTP group boundaries"). brain/architecture/shared-crates.md, rv-client.

**Revisit** If a deployment needs redirects (a moved instance) or larger pages.
