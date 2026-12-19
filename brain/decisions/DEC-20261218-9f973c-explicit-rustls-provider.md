# DEC-20261218-9f973c The rustls provider is chosen explicitly

**Kind** Rule

**Status** active

**Who** unknown, implemented in 3fdb3bf25.

**When** 2026-10-06

**What** The process installs one rustls crypto provider before opening any TLS connection.

**Why** Two providers are compiled in (ring through rv-client's reqwest, aws-lc-rs through ours), and rustls then panics a wss connection instead of guessing, which silently kept every HTTPS server's live connection down.

**Where** `crates/rv-provider/src/tls.rs#ensure_provider`.

**Tests** `crates/rv-provider/src/tls.rs` unit tests.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Fix 3fdb3bf25 (2026-10-06).

**Revisit** When only one rustls provider remains in the dependency tree.
