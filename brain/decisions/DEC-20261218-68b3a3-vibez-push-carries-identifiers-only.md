# DEC-20261218-68b3a3 Vibez push carries identifiers, never content

**Kind** Rule

**Status** active

**Who** Unknown who chose it for Vibez; implemented by an agent (commit 66b032b27). It matches the maintainer's 2026-07-16 decision that no message content goes through Google or Apple on Rocket.Chat.

**When** 2026-10-03

**What** A Vibez push is an FCM HTTP v1 message whose data names only the instance, epoch, user, device, notification, room, message and thread; the iOS alert says a generic "New message", and the app fetches the content through the authenticated message API. Push leases in SQL hold identifiers only.

**Why** Push providers must never see private text, and a stored job must not become a second copy of it.

**Where** `apps/server/src/push.rs#register` `apps/server/src/push.rs#enqueue` `apps/server/src/push.rs#content` `crates/rv-protocol/src/push.rs`

**Tests** `apps/server/src/push/tests.rs`

**Evidence** Commit 66b032b27 (push.rs). The 2026-07-16 decision is recorded in brain/architecture/rocket-chat-facts.md, The target server.

**Revisit** If an operator wants previews in notifications and accepts the provider seeing them.
