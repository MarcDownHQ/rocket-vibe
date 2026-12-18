# DEC-20261218-462ff7 Vibez permissions are recomputed by the server under locks

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 032c83107).

**When** 2026-10-01

**What** Room and message permissions sent to clients are hints for the interface only; every mutation recomputes the actor's role and grants under the room's locks, and administration never bypasses room membership for private rooms.

**Why** A client's booleans can be stale or forged; deciding again inside the transaction is the only way a demotion or removal takes effect on the very next write.

**Where** `apps/server/src/permissions.rs#room` `apps/server/src/permissions.rs#require_send` `apps/server/src/room_details.rs#apply`

**Tests** `apps/server/tests/room_details.rs` (settings_enforce_privacy_authority_readonly_and_closed_inputs)

**Evidence** Commits 032c83107 (permissions.rs) and fcb411def (room_details.rs, "No admin bypass"). brain/architecture/server.md, section What it serves.

**Revisit** If delegated roles or custom permission sets are introduced.
