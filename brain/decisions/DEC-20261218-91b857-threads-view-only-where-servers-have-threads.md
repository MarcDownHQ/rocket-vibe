# DEC-20261218-91b857 The Threads view reaches every server with threads, and only those

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-11-07

**What** The account's threads view is offered on Mattermost and kChat, Vibez, Slack and Teams, gated by what each server can do; Rocket.Chat (no cross-room thread route) and WhatsApp (no threads) are `n/a` and get no substitute assembled by walking rooms; Teams reads its activity feed's channel threads, read-only.

**Why** A view the server does not have would not match what its own clients show; Teams has no thread list, but its Activity names the channel threads that notified me, which is what Teams itself shows.

**Where** `apps/desktop/crates/rv-core/src/provider.rs#thread_inbox_available` `apps/desktop/crates/rv-core/src/native/thread_inbox.rs` `apps/desktop/crates/rv-core/src/mattermost/threads.rs` `apps/desktop/crates/rv-core/src/slack/threads.rs` `apps/desktop/crates/rv-core/src/teams/threads.rs` `packages/provider-api/src/provider.ts#threadInbox` `apps/mobile/providers/mattermost/threads.ts` `apps/mobile/providers/vibez/threadInbox.ts` `apps/server/src/threads.rs` `apps/server/migrations/0067_thread_inbox.sql` `packages/provider-slack/src/threads.ts#SlackThreads` `packages/provider-teams/src/threads.ts#TeamsThreadInbox`

**Tests** `apps/desktop/crates/rv-core/tests/native_thread_inbox.rs` `apps/mobile/providers/vibez/threadInbox.test.ts` `apps/mobile/providers/mattermost/threads.test.ts` `packages/provider-slack/src/threads.test.ts` `packages/provider-teams/src/threads.test.ts`

**Evidence** Moved from brain/decisions.md, section 'The Threads view reaches every server that has threads, and only those (2026-11-07)'. Commits 4e4d9e628, ebd6be661 (Teams activity feed). Teams writes wait for a test tenant.

**Revisit** If Rocket.Chat adds a cross-room thread route, or a Teams test tenant allows thread writes.
