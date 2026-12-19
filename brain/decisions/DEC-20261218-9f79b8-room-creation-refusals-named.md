# DEC-20261218-9f79b8 Refused room creation is explained per server

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in 113edef28.

**When** 2026-10-13

**What** A refused room creation shows a sentence chosen from the server's answer: Vibez `permission_denied`, Rocket.Chat 403 on `channels.create` and `error-not-allowed` on `groups.create` for a missing right, and its own types for a taken or malformed name; the key is translated at display time.

**Why** The two Rocket.Chat routes refuse the same missing right differently, and a generic error leaves the user unable to tell a bad name from a missing right.

**Where** `apps/mobile/lib/roomCreation.ts#creationRefusal` `apps/mobile/lib/roomCreation.ts#roomLimitRefusal`

**Tests** `apps/mobile/lib/roomCreation.test.ts`

**Evidence** 113edef28 (2026-10-13). brain/architecture/rocket-chat-facts.md "Creating rooms" (probed on 8.5.1 and read in the bundle, 2026-10-13).

**Revisit** Revisit if Rocket.Chat unifies its creation errors.
