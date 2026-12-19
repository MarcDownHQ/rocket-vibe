# DEC-20261218-42774b Hidden-content push is kept

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-07-16

**What** Push_request_content_from_server stays on: each push carries only a messageId and the native service fetches content with an authenticated push.get, with a WorkManager retry on failure; bursts degrade to New message; no fix may propose lifting it.

**Why** Nothing readable must reach Google or Apple.

**Where** `apps/mobile/plugins/with-fcm-deeplink.js`; `apps/mobile/plugins/ios-notification-service/NotificationService.swift`.

**Tests** `apps/mobile/plugins/with-fcm-deeplink.test.mjs`.

**Evidence** Moved from brain/decisions.md, section 'Push'. push.get fetch 568070275 (2026-07-13); decision dated 2026-07-16 in brain/architecture/rocket-chat-facts.md.

**Revisit** Never, unless the maintainer reverses it.
