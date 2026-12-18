# DEC-20261218-06c6e8 Every provider's file sends go through the one uploads table

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in 7d10fa692 (WhatsApp) and f1100377e (Slack).

**When** 2026-10-12

**What** Files sent on Slack and WhatsApp are rows of the same `uploads` table as Rocket.Chat's: a pass claims a `pending` row (`pending` to `sending`, refused when another pass took it), and the room screen draws sending, and failed with Retry and Discard, the same way on every provider. Slack sends through `files.getUploadURLExternal`, the bytes, then `files.completeUploadExternal`, which posts the message; WhatsApp keeps the row until the engine reports the message.

**Why** One queue and one set of states keep the room screen and the retry rules provider-neutral.

**Where** `packages/provider-api/src/uploads.ts#UploadStore` `packages/provider-slack/src/uploads.ts#SlackUploadQueue` `packages/provider-whatsapp/src/files.ts#WhatsAppFiles`

**Tests** `packages/provider-slack/src/uploads.test.ts` `packages/provider-whatsapp/src/files.test.ts`

**Evidence** Commits 7d10fa692 (WhatsApp files), f1100377e (Slack uploads), f74315e88 (`UploadStore` moved into provider-api). No legacy decision entry.

**Revisit** If a provider needs a state the uploads table cannot hold.
