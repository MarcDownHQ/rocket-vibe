# DEC-20261218-349193 History reaches a new device through a signed share (path A)

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit a109d8247).

**When** 2026-10-05

**What** A new device of an account asks for history with a signed request; an approving device uploads signed, opaque history records per period, and the server keeps the bytes and decides only who may write or read them; period secrets, recipient keys and documents never reach it, and no proof grants a read right by itself: each device re-checks its own directory, request and time window. Recovered history is kept apart from the device's own journal.

**Why** A new phone should show past messages without the server ever being able to read them or hand them to a device the account did not approve.

**Where** `apps/server/src/e2ee/history.rs#publish_request` `apps/server/src/e2ee/history.rs#share` `apps/server/src/e2ee/history.rs#PAGE_BYTES` `crates/rv-crypto-public/src/history.rs#REQUEST_DOMAIN` `crates/rv-crypto-public/src/history.rs#MAX_PERIODS` `crates/rv-crypto/src/groups/archive/recovered.rs#recovered_history` `crates/rv-crypto-mobile/src/history.rs`

**Tests** `apps/server/src/e2ee/history/tests.rs` `crates/rv-crypto/src/groups/history_tests.rs` `crates/rv-crypto-mobile/src/history/tests.rs`

**Evidence** Commits a109d8247 (server history shares), bb49d6102 (recovered history), 39dd0add5 (history share vector); docs/protocol/E2EE_HISTORY.md.

**Revisit** If history must reach another account (it never does today).
