# DEC-20261218-6636af Vibez session renewal is client-driven and replay-safe

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 39d26072b).

**When** 2026-10-01

**What** The client proposes its next token under an `operation_id` (`/auth/renew`); the same request within 5 minutes succeeds again, a different successor for a spent token revokes the whole device, and the old token stops authenticating as soon as the successor commits; sessions last 30 days, 64 live per user.

**Why** A renewal whose answer is lost must be retryable without locking the user out, while a stolen token replayed with another successor must kill the device rather than fork it.

**Where** `apps/server/src/sessions.rs#renew` `apps/server/src/sessions.rs#revoke` `crates/rv-client/src/lib.rs#end_rotation`

**Tests** `apps/server/tests/server.rs` (auth/renew) `apps/server/tests/factors.rs`

**Evidence** Commit 39d26072b (sessions.rs). brain/architecture/server.md, section Accounts and sessions; brain/architecture/shared-crates.md, rv-client (2026-11-02 rotation handling).

**Revisit** If refresh tokens separate from access tokens are introduced.
