# DEC-20261224-fc7468 What a gap hid is announced once per conversation

**Kind** Rule

**Status** active

**Who** The maintainer chose one notification per conversation with missed messages, rather than none or one per message (2026-12-24). The implementing agent chose the limits below.

**When** 2026-12-24

**What** After a reconnection, each conversation written to meanwhile and still unread gets one notification: its newest message, the title counting them when there are several. The usual rules decide what counts (preference, room choice, mentions, do not disturb). What came before an app's first connection keeps its unread mark only. Rocket.Chat, Mattermost, kChat, Slack and Teams read back at most six conversations, those naming me first, then direct ones, then the newest.

**Why** Messages missed while asleep or offline were stored in silence, so a mention could stay unseen; one notification each would flood after a night. Rocket.Chat answers ten history reads a minute, hence the six.

**Where** `apps/desktop/crates/rv-core/src/missed.rs` `apps/desktop/crates/rv-core/src/session.rs#announce_missed` `apps/desktop/crates/rv-core/src/native/notifications.rs#publish_missed` `apps/desktop/crates/rv-core/src/whatsapp_session.rs#announce_late` `apps/web/src/notifications.ts#gathered` `apps/web/src/app.ts#notifyMissed`

**Tests** `apps/desktop/crates/rv-core/tests/supervisor.rs` `apps/desktop/crates/rv-core/tests/native_notifications.rs` `apps/desktop/crates/rv-core/tests/whatsapp.rs` `apps/web/tests/notifications.test.ts` `apps/web/tests/notifications.mjs`

**Evidence** The live list is compared with the room list as it stood when the connection went. On Teams the same comparison runs every two minutes, since its server drops a push now and then without saying so.

**Revisit** If six conversations prove too few after a long absence.
