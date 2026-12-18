# DEC-20261218-6c3962 The desktop keeps every signed-in account connected; mobile polls

**Kind** Rule

**Status** active

**Who** The maintainer requested it, replacing the polling rail.

**When** 2026-10-12

**What** rv_core::supervisor holds every account's session; background accounts subscribe only to their account-wide streams, switching reuses the running session, leaving the screen closes the open room and voice session, and the supervisor announces only non-open accounts; mobile keeps the open server alone connected and polls the others once a minute in the foreground.

**Why** A message or call on an account not on screen must notify at once, which a minute poll cannot do, and a desktop pays little for a few sockets; on mobile the servers already push and more sockets cost battery.

**Where** `apps/desktop/crates/rv-core/src/supervisor.rs`; `apps/mobile/lib/accountUnread.ts`. `apps/desktop/crates/rv-ffi/src/background.rs`

**Tests** `apps/desktop/crates/rv-core/tests/supervisor.rs`; `apps/mobile/lib/accountUnread.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Implemented in b2e5f17c3 (2026-10-12).

**Revisit** If background sockets hit the 10 calls a minute budget at reconnection.
