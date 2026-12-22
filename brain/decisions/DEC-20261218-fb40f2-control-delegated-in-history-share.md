# DEC-20261218-fb40f2 Control is delegated inside a history share

**Kind** Rule

**Status** active

**Who** unknown, recorded in 607397b82.

**When** 2026-10-06

**What** The account's private root rides in the history share's HPKE envelope on an explicit, irreversible choice, and is adopted only if it is exactly the account's root; no server route or code transfer was added.

**Why** The share already binds a request signed by a verified sibling, a human fingerprint comparison and an envelope to that request, so a new ceremony would add risk without adding trust.

**Where** `crates/rv-crypto/src/history.rs#delegate`; `crates/rv-crypto/src/account/history.rs#adopt_control`; `crates/rv-crypto/src/groups/history.rs#history_share_begin`. `apps/desktop/crates/rv-core/src/native/crypto/enrollment/history.rs`

**Tests** `crates/rv-crypto/src/history/tests.rs`; `crates/rv-crypto/src/account/history/tests.rs`. `apps/desktop/crates/rv-core/tests/native_crypto/history.rs`

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Recorded in 607397b82 (2026-10-06).

**Revisit** If delegation must happen without a verified sibling device.
