# DEC-20261218-fd8601 A Vibez read is revalidated before its body leaves

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit e02e5e248).

**When** 2026-10-01

**What** A read records the grants it relied on (account activation, room authority, membership versions, data epoch) and re-checks them under database row locks held until the HTTP body or WebSocket frame is submitted; if one moved, the answer is 409 `delivery_revalidate` instead of the data, and `rv-client` treats a 401 sent with a token being rotated as that same retryable 409.

**Why** Without it a revocation (removal from a room, account disabled, restore) races an in-flight read and the client receives data it was no longer allowed to see; there is no process-local ACL cache to invalidate, so the database is the only arbiter.

**Where** `apps/server/src/delivery.rs#ReadProof` `apps/server/src/delivery.rs#Scope` `crates/rv-client/src/lib.rs#begin_rotation`

**Tests** `apps/server/src/delivery.rs` (inline tests on delivery_revalidate) `apps/server/tests/files.rs` (file_stream_revalidates_membership)

**Evidence** Commit e02e5e248 (delivery.rs). rv-client rotation mapping dated 2026-11-02 in brain/architecture/shared-crates.md. brain/architecture/server.md, section Sync and real time.

**Revisit** If real time moves from polling to pub/sub and frames are no longer read inside a transaction.
