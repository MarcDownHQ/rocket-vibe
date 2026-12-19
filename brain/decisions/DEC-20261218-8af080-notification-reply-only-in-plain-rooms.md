# DEC-20261218-8af080 A notification reply is offered only in a known plain room

**Kind** Rule

**Status** active

**Who** The maintainer decided, from the 2026-11 review.

**When** 2026-11-30

**What** The native notification code reads the account's own SQLite and offers Reply only on a room whose `encrypted` column says not encrypted (unknown means no Reply); the reply carries a client `_id` kept across a retry, and a 400 or a lost answer is settled by `chat.getMessage` before saying not sent.

**Why** Rocket.Chat's push names the message type, not the room's encryption, and with `E2E_Allow_Unencrypted_Messages` on a plaintext reply in an encrypted room would be stored in clear; replaying an accepted `_id` answers 400, so only a read tells delivered from refused.

**Where** `apps/mobile/plugins/with-fcm-deeplink.js` `apps/mobile/modules/notification-reply/ios/NotificationReplyAppDelegate.swift` `apps/mobile/modules/notification-reply/ios/SessionPush.swift` `apps/desktop/crates/rv-gtk/src/notifier/portal.rs`

**Tests** `apps/mobile/plugins/with-fcm-deeplink.test.mjs`

**Evidence** Moved from brain/decisions.md, section 'A notification reply is offered only in a room known not to be encrypted, and is idempotent (2026-11-30)'. Commit b90eed7dd.

**Revisit** If Rocket.Chat's push starts naming the room's encryption.
