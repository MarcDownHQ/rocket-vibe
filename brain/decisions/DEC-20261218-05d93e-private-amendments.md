# DEC-20261218-05d93e Private edits, deletions and reactions are encrypted amendments

**Kind** ADR

**Status** active

**Who** unknown, recorded in 1c5811165 and 2b0657a24.

**When** 2026-10-05

**What** In a Vibez encrypted room an edit, deletion or reaction is a new encrypted message naming its target, checked by the server only for room, author and thread and applied by every reader when projecting the journal newest first; amendments go through the normal outbox.

**Why** The server never sees private text so it cannot rewrite or erase it, and must not learn the emoji; the outbox gives amendments resume and cancel for free.

**Where** `crates/rv-crypto/src/groups/amendments.rs#Edit`; `crates/rv-crypto/src/groups/messages.rs#prepare_amendment`; `apps/server/migrations/0047_e2ee_amendments.sql`.

**Tests** `crates/rv-crypto/src/groups/amendment_tests.rs`; `apps/mobile/providers/vibez/cryptoConversations.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Recorded in 1c5811165 (2026-10-05); reactions in 2b0657a24.

**Revisit** If recall of already delivered copies becomes a requirement.

**Alternatives** Server-side edit and delete routes acting on ciphertext.

**Consequences** A deletion hides but cannot recall copies already received; readers need the target in their journal to apply an amendment.
