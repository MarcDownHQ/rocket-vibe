# DEC-20261218-670bd7 Vibez push trusts the saved account identity, never the payload

**Kind** Rule

**Status** active

**Who** unknown, implemented in 66b032b27.

**When** 2026-10-03

**What** Registering a device for Vibez push is account-scoped: the receipt must name the session's instance, data epoch and a well-formed device id, and the native receiver trusts only that saved identity, never a URL carried by the FCM message.

**Why** A push payload passes through Google and can be forged or stale; following a URL from it would point the app at another server with the account's credentials.

**Where** `apps/mobile/providers/vibez/push.ts#registerNativePush`

**Tests** `apps/mobile/providers/vibez/push.test.ts`

**Evidence** Commit 66b032b27 (2026-10-03, 'deliver durable native FCM push and Android notification replies').

**Revisit** If Vibez push moves off FCM or carries content.
