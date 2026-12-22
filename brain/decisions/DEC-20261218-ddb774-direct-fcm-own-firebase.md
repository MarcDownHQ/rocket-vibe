# DEC-20261218-ddb774 Push goes direct through FCM HTTP v1 to our own Firebase project

**Kind** ADR

**Status** active

**Who** The maintainer.

**When** 2026-07-13

**What** Rocket.Chat pushes to the app through FCM HTTP v1 using the project's own Firebase project and service account, configured on the administered server.

**Why** The public push gateway only serves the official app ids; a foreground service with a permanent socket is capped by Android 15 and drains battery; local notifications from the socket die with the process.

**Where** `apps/mobile/plugins/with-fcm-deeplink.js`; `apps/mobile/modules/fcm-token/**`; `apps/mobile/plugins/native-push-source.js`. `apps/mobile/lib/push.ts#getFcmToken` `apps/mobile/lib/pushToken.ts#registerToken`

**Tests** `apps/mobile/plugins/with-fcm-deeplink.test.mjs`.

**Evidence** Moved from brain/decisions.md, section 'Push'. push.get path 568070275 (2026-07-13); see docs/PUSH.md.

**Revisit** If the official gateway accepts third-party app ids.

**Alternatives** The Rocket.Chat gateway; a foreground service with a permanent socket; local notifications only.

**Consequences** The server must be configured (and patched to keep the official apps working); Google Play Services are required.
