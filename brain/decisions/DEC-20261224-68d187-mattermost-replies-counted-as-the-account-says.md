# DEC-20261224-68d187 Mattermost replies counted as the account says

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of the comparison with other clients to be fixed (2026-12-23). Asked about this setting, they had not settled it; the implementing agent chose to follow the account.

**When** 2026-12-24

**What** On Mattermost and kChat, thread replies count in a conversation's unread number when the account does not collapse its threads, and stay out of it when it does. The server's `CollapsedThreads` decides alone when it is `always_on` or `disabled`, else the account's `collapsed_reply_threads` preference, else the server's default. A change made elsewhere applies at once. When neither can be read, what was known stays, and collapsed is assumed first. The rooms still show root posts only, and the mention count is the same in both cases.

**Why** The unread number always left replies out, so an account that expands its threads saw a room as read while the official app showed it unread. A setting of our own would disagree with the other clients of the same account.

**Where** `apps/desktop/crates/rv-core/src/mattermost/directory.rs` `apps/desktop/crates/rv-core/src/mattermost/sync.rs` `apps/desktop/crates/rv-core/src/mattermost/translate.rs#counts` `apps/mobile/providers/mattermost/auth.ts` `apps/mobile/providers/mattermost/catchUp.ts` `apps/mobile/providers/mattermost/directory.ts#collapsedThreadsOf` `apps/mobile/providers/mattermost/live.ts` `apps/mobile/providers/mattermost/translator.ts#membershipCounts`

**Tests** `apps/desktop/crates/rv-core/tests/mattermost.rs` `apps/mobile/providers/mattermost/catchUp.test.ts` `apps/mobile/providers/mattermost/live.test.ts` `apps/mobile/providers/mattermost/translator.test.ts` `apps/mobile/providers/mattermost/unread.test.ts`

**Evidence** Mattermost's own mobile app reads both settings the same way (`app/utils/thread/index.ts`). The 11.11 bench answers `always_on`. Neither the other server values nor kChat's value was probed.

**Revisit** If the apps show replies inside the room, or if kChat counts otherwise.
