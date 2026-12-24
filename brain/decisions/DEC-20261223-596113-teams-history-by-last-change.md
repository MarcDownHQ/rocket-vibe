# DEC-20261223-596113 Teams history may be listed by last change

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of the Teams audit to be fixed (2026-12-23); an agent chose the rules below.

**When** 2026-12-23

**What** A page of Teams messages is stored without assuming it is ordered by arrival. Paging follows the link the chat service gave, not the oldest id shown, through up to ten empty pages; the past ends only when no link is left. A full page with none of its messages held and starting after the newest one held is a hole: the stored messages are replaced. A live message for a room that missed some reads those first. A list of conversations that stopped before its end removes no room. What the chat service says of a chat (topic, members, read horizon, unread mark, hidden since) wins over an older snapshot.

**Why** An edit or a reaction may move an old message to the top of a listing. Reading that page as arrivals ended the history early, hid holes, and wiped rooms that had none. The rule holds whichever way the service orders its pages, which is not proven.

**Where** `crates/rv-teams/src/translate.rs` `apps/desktop/crates/rv-core/src/teams/sync.rs` `apps/desktop/crates/rv-core/src/session.rs` `packages/provider-teams/src/sync.ts` `packages/provider-teams/src/translate.ts` `packages/provider-api/src/sync.ts` `packages/provider-api/src/testing.ts` `apps/mobile/db/store.ts` `apps/mobile/db/upserts.ts` `apps/mobile/app/room/[rid].tsx`

**Tests** `apps/desktop/crates/rv-core/tests/teams_reliability.rs` `packages/provider-teams/src/reliability.test.ts` `packages/provider-teams/src/translate.test.ts` `apps/mobile/db/outboxStore.test.ts`

**Evidence** Other Teams clients read `version` as the order of a listing; not probed here. The probe: edit a message older than a page, read `messages?pageSize=50`, and look at its place and `version`. The hidden times are read from those clients too, and their live values were not dumped.

**Revisit** When the ordering is probed, or the hidden times turn out to mean something else.
