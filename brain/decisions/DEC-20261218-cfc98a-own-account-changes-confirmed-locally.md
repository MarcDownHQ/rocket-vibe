# DEC-20261218-cfc98a My own account changes send only what changed and are confirmed without waiting for a broadcast

**Kind** Rule

**Status** active

**Who** unknown, implemented by the implementing agent in ec7c92f29 and eda0ef8ab.

**When** 2026-09-24

**What** Editing my profile sends only the fields that changed, asks for the current password only when the username or e-mail changes, and a presence change keeps my custom status text; each is applied from the server's answer rather than from a live event, on Rocket.Chat, Mattermost and kChat alike.

**Why** Rocket.Chat broadcasts no display-name change and the providers do not always echo my own presence, so waiting for an event would leave the screen stale; resending unchanged fields would trigger needless password prompts and overwrite the custom status.

**Where** `apps/desktop/crates/rv-core/src/account.rs#basic_info_changes` `apps/desktop/crates/rv-core/src/account.rs#needs_password`

**Tests** `apps/desktop/crates/rv-core/tests/own_activity.rs` `apps/desktop/crates/rv-core/src/account.rs` inline unit tests

**Evidence** ec7c92f29 (my account: me, status, basic info, 2026-09-24), eda0ef8ab (preserve status on activity change, 2026-10-11). The missing name broadcast is a probed Rocket.Chat 8.5 fact in brain/architecture/rocket-chat-facts.md. Who asked is not recorded.

**Revisit** When the servers broadcast my own profile and presence reliably, confirm from the event instead.
