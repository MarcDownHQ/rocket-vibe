# DEC-20261218-5e69a9 No abuse limit is shared by every client

**Kind** Rule

**Status** active

**Who** The maintainer decided, from the 2026-11 security review.

**When** 2026-11-30

**What** Vibez abuse limits key on the name, the token, the target account and the client (an IPv6 client by its /64), never on one budget every client draws from; an absolute net survives only where storage could otherwise grow without bound, set high (50,000 recovery receipts); uploads get a per-account quota and deleted messages give bytes back; room creation and member additions are limited per actor and memberships capped at 500.

**Why** A shared budget is a lockout anyone can trigger: 120 sign-ins a minute fell to four IPv4 addresses or one IPv6 /64, and 1000 live recovery receipts to one address. CPU stays bounded by the Argon2 semaphore. The 500 cap is half the 1000 rooms a paged snapshot admits, so nobody can be added into an account that can no longer sync.

**Where** `apps/server/src/limits.rs#login_attempt` `apps/server/src/limits.rs#MEMBERSHIPS_PER_USER` `apps/server/src/client_address.rs#limit_subject` `apps/server/src/email_recovery.rs#RECEIPTS_TOTAL` `apps/server/src/files.rs#QUOTA_BYTES` `apps/server/migrations/0069_upload_quotas.sql`

**Tests** `apps/server/src/limits.rs` `apps/server/src/client_address.rs` `apps/server/src/email_recovery/tests.rs` `apps/server/tests/recovery.rs`

**Evidence** Moved from brain/decisions.md, section 'No abuse limit is shared by every client (2026-11-30)'. Commits a3e9b390a, 64ccdec97. The legacy unpaged snapshot's 100-room refusal is not a constraint since every current client pages.

**Revisit** If a botnet-scale attack fills a per-client-keyed store, or the paged snapshot limit changes.
