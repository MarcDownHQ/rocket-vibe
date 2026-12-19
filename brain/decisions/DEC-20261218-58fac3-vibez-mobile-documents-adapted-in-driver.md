# DEC-20261218-58fac3 Vibez documents are adapted to existing message widgets in the driver

**Kind** Rule

**Status** active

**Who** unknown, implemented in d278c3e0f.

**When** 2026-10-02

**What** Vibez's structured message documents (markdown, integration cards, room activity, link previews) are turned into the rows and attachments the existing message widgets already render, inside the driver, so the screens stay protocol-neutral; a link preview's image is read as a file scoped to its message.

**Why** The widgets were built for Rocket.Chat's shapes; adapting at one boundary avoids a second rendering path per screen.

**Where** `apps/mobile/providers/vibez/markdown.ts` `apps/mobile/providers/vibez/cards.ts#integrationCards` `apps/mobile/providers/vibez/systemMessages.ts` `apps/mobile/providers/vibez/linkPreviews.ts#linkPreview`

**Tests** `apps/mobile/providers/vibez/markdown.test.ts` `apps/mobile/providers/vibez/cards.test.ts` `apps/mobile/providers/vibez/linkPreviews.test.ts`

**Evidence** Commits d278c3e0f (2026-10-02, 'adapt native documents to existing message widgets'), 7aceb4050 (2026-10-03, activity), 6c85995d6 and 97c09c4f6 (2026-10-03, cards and previews). systemMessages.ts has no dedicated test.

**Revisit** If the mobile screens get a renderer for Vibez documents of their own.
