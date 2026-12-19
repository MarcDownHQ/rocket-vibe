# DEC-20261218-d5093a iOS push also goes through FCM

**Kind** Rule

**Status** active

**Who** unknown, implemented in 87fb3102b.

**When** 2026-09-25

**What** iOS receives push through FCM with a Notification Service Extension that calls push.get; Rocket.Chat needs no APNs settings.

**Why** One push path for both platforms, and hidden content stays hidden on iOS too.

**Where** `apps/mobile/plugins/with-ios-push.js`; `apps/mobile/plugins/ios-notification-service/NotificationService.swift`.

**Tests** `apps/mobile/plugins/with-ios-push.test.mjs`; `apps/mobile/scripts/ios-push-check.swift`.

**Evidence** Moved from brain/decisions.md, section 'Push'. Notification service extension added in 87fb3102b (2026-09-25).

**Revisit** If FCM stops relaying to APNs for this app.
