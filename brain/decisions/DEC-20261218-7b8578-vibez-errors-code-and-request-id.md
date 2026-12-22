# DEC-20261218-7b8578 Vibez errors carry a code and a request id, never a diagnostic

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent with the server bootstrap (commit 7a3fa5b4d).

**When** 2026-09-30

**What** Every Vibez error response is `{code, request_id}` with a fixed status per code (400 `invalid_request`, 401 `session_rejected`, 403 `permission_denied`, 404 `not_found`, 409 `operation_conflict`, 429 with `Retry-After`, 500 `internal_error`); a database error is logged server-side and answered as a bare 500.

**Why** Clients branch on stable codes, not on prose, and SQL text or credentials must never leak through an error body; the random request id lets an operator match a report to the log line.

**Where** `apps/server/src/error.rs#Error` `apps/server/src/error.rs#into_response`

**Tests** `apps/server/tests/server.rs` `apps/server/tests/native_client.rs`

**Evidence** Commit 7a3fa5b4d; the `From<sqlx::Error>` conversion carries the rule in place. brain/architecture/server.md, section HTTP. No dedicated test asserts the absence of SQL text; the integration tests assert the codes.

**Revisit** If clients need structured error details (field names, limits) in the body.
