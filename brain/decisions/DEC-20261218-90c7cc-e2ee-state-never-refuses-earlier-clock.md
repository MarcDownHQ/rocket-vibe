# DEC-20261218-90c7cc The E2EE state never refuses an earlier clock

**Kind** Rule

**Status** active

**Who** The maintainer decided, from the 2026-11-29 security review.

**When** 2026-11-30

**What** Key-package, enrollment, group state, the message and group settlement ledgers and the journal cursor keep `max(stored, now)` instead of refusing a time earlier than the last stored; the request cooldown after a 429 is rebased to the new time with its remaining length (at most 300 s) when the clock is set back.

**Why** A clock set back blocked publication, device approval and every encrypted operation until it caught up, and the refusal protected nothing: lifetimes are still checked against the given time, the server checks packages, requests and Grants against its own clock, and local clocks only order local records.

**Where** `crates/rv-crypto/src/packages.rs` `crates/rv-crypto/src/identity/enrollment.rs` `crates/rv-crypto/src/groups.rs` `crates/rv-crypto/src/groups/journal.rs` `crates/rv-crypto/src/groups/settlement.rs` `crates/rv-crypto/src/delivery.rs#Cooldown`

**Tests** `crates/rv-crypto/src/groups/delivery_tests.rs` `crates/rv-crypto/src/identity/enrollment/tests.rs` `crates/rv-crypto/src/groups/journal_tests.rs` `crates/rv-crypto/src/packages/tests.rs`

**Evidence** Moved from brain/decisions.md, section 'The E2EE state never refuses an earlier clock (2026-11-30)'. Re-approving a purged request still needs the user's consent on its preview.

**Revisit** If a local record starts being pruned or trusted by age.
