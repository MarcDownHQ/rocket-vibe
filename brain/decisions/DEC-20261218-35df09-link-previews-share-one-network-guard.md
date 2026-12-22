# DEC-20261218-35df09 Own link previews share the server's guarded collector

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent when the WhatsApp engine moved to Rust (commit 92b17fc76).

**When** 2026-10-24

**What** Link previews of my own WhatsApp messages are fetched by the Vibez server's collector, moved unchanged into `crates/rv-link-preview` so the server and the engine share one guard against reaching the local network: only ports 80 and 443, public addresses only, DNS pinned on every redirect.

**Why** The Go fetcher it replaced was looser; one shared, stricter guard means a crafted URL in a message cannot make either the server or a client probe private addresses.

**Where** `crates/rv-link-preview/src/lib.rs#public_address` `crates/rv-link-preview/src/lib.rs#web_url` `crates/rv-link-preview/Cargo.toml`

**Tests** `crates/rv-link-preview/src/tests.rs`

**Evidence** Moved from brain/decisions.md, section 'WhatsApp in Rust: whatsapp-rust vendored, our own Signal (2026-10-23)'. Commit 92b17fc76 (the link preview collector in its own crate).

**Revisit** If previews must reach a non-standard port or an intranet host on purpose.
