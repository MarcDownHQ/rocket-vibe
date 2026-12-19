# DEC-20261218-8d73e0 Rocket.Chat bulk deletion and last-owner effects are confirmed first

**Kind** Rule

**Status** active

**Who** The review of the administration branch decided.

**When** 2026-10-08

**What** The apps call `moderation.user.deleteReportedMessages` (every reported message of the author) only after a second explicit confirmation naming how many messages go, and deactivate or delete a user first without `confirmRelinquish`, naming the rooms Rocket.Chat would delete or reassign before retrying.

**Why** `chat.delete` needs room access, so the bulk route is the only way around it, and an admin asking to delete one message must not lose others or rooms by surprise.

**Where** `apps/mobile/providers/rocketchat/admin.ts#deleteAuthorReportedMessages`; `apps/mobile/providers/rocketchat/admin.ts#relinquishing`; `apps/desktop/crates/rv-core/src/admin.rs#delete_author_reported_messages`; `apps/desktop/crates/rv-core/src/admin.rs#LastOwner`.

**Tests** `apps/mobile/providers/rocketchat/admin.test.ts`; `apps/desktop/crates/rv-core/tests/admin.rs`.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Server behaviour probed on 8.5.1 on 2026-10-07/08 (brain/architecture/rocket-chat-facts.md, Administration endpoints).

**Revisit** If Rocket.Chat adds an admin route deleting one message without room access.
