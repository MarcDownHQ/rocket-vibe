# DEC-20261223-a2bf8d A notification trusts the provider on who a message names

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of a provider audit to be fixed, with a clear placeholder for any message kind the apps cannot render (2026-12-23). The implementing agent chose the rules below.

**When** 2026-12-23

**What** Whether a message names me is the provider's word when it gives one: Mattermost's and kChat's `mentions`, Slack's mentions and user groups. Only without it is my name looked for in the text, in any case and before any punctuation. A reply in a Rocket.Chat thread I follow counts as wanted. A post from an incoming webhook I created is not mine: it notifies and counts as unread.

**Why** The server knows groups, nicknames and keywords the text does not show, and a text search missed a name followed by a comma. A webhook's post carries its creator's id, so each alert marked the whole channel read.

**Where** `apps/desktop/crates/rv-core/src/notify.rs` `apps/desktop/crates/rv-core/src/session.rs#incoming` `apps/desktop/crates/rv-core/src/mattermost/sync.rs` `apps/mobile/providers/mattermost/live.ts`

**Tests** `apps/desktop/crates/rv-core/tests/supervisor.rs` `apps/mobile/providers/mattermost/live.test.ts`

**Evidence** The webhook post's author was probed on 2026-10-17 (`docs/MATTERMOST.md`). That following a Rocket.Chat thread should notify follows the meaning of the server's follow button; highlight words are not handled, the server's own notification stream not having been probed.

**Revisit** If the Rocket.Chat notification stream is probed and names the messages to announce.
