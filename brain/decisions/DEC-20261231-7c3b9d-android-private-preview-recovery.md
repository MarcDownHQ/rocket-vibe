# DEC-20261231-7c3b9d Give Android background preview requests time to recover

**Kind** Rule

**Status** active

**Who** The implementing agent chose the recovery policy.

**When** 2026-12-31

**What** Keep the direct Rocket.Chat push fetch at three seconds each for connection and read. Allow fifteen seconds each for WorkManager, matching the REST timeout value. Base rate-limit delays on the response clock when available. Recheck the session before publishing a recovered preview and guard fallback posting with the delivery lock.

**Why** A slow server can exceed the direct timeout on every retry. A failed redelivery racing a successful retry can leave a second, generic notification. The push still carries no message content.

**Where** `apps/mobile/plugins/with-fcm-deeplink.js#kotlinSource`.

**Tests** `apps/mobile/plugins/with-fcm-deeplink.test.mjs`.

**Evidence** A local HTTP fixture delaying a preview by 3.7 seconds timed out on the direct Kotlin path and succeeded with the worker budget. The generation tests cover the separate timeouts and fallback guard.

**Revisit** Revisit if delivery moves out of WorkManager or the provider changes hidden pushes.
