# DEC-20261218-1e1d3f A private message's id is derived from its proof

**Kind** Rule

**Status** active

**Who** The internal crypto review found the flaw; recorded in c72ecc3eb.

**When** 2026-10-06

**What** A private message's id is SHA-256 over a domain and the proof fingerprint, truncated to 16 bytes, and every client refuses another id.

**Why** Amendments, replies and files name their target by id, and a server-chosen id bound to nothing signed let the server relabel which message they meant.

**Where** `crates/rv-crypto-public/src/messages.rs#message_id`.

**Tests** `crates/rv-crypto/src/groups/journal_tests.rs`; `crates/rv-crypto/src/groups/delivery_tests.rs`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Finding of the internal review (docs/protocol/E2EE_REVIEW.md), not the independent review RFC 0002 requires.

**Revisit** When the independent review reports on message identity.
