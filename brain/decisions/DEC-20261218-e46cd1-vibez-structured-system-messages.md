# DEC-20261218-e46cd1 Vibez system messages are structured and written with their change

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 7aceb4050).

**When** 2026-10-03

**What** Room activity (joins, renames, role changes) is a structured system message inserted inside the same transaction as the room mutation, after its locks and room event; clients project it into their existing system rows from the structure, never from prose, and it does not count as unread chat.

**Why** Activity must never disagree with the change it reports, and each client must word it in its own language.

**Where** `apps/server/src/system_messages.rs#insert` `apps/server/src/system_messages.rs#publish` `crates/rv-protocol/src/system.rs#presentation`

**Tests** `apps/server/tests/room_details.rs` (structured_activity_is_atomic_idempotent_private_and_not_unread_chat)

**Evidence** Commit 7aceb4050. docs/protocol/SYSTEM_MESSAGES.md.

**Revisit** If activity must be hidden or aggregated per room.
