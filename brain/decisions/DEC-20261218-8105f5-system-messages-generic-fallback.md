# DEC-20261218-8105f5 Unknown system messages show a generic sentence

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in 213eba8e1.

**When** 2026-07-10

**What** Rocket.Chat system messages are worded by the app from their type, reading `msg` as the action's parameter and `u` as who acted; an unknown type shows a neutral generic sentence instead of nothing, and the translator is injected so the module stays pure.

**Why** The server adds types with every version, and a room that silently loses events is more confusing than a neutral mention.

**Where** `apps/mobile/lib/systemMessages.ts#systemText` `apps/mobile/lib/systemMessages.ts#systemPreview`

**Tests** `apps/mobile/lib/systemMessages.test.ts`

**Evidence** 213eba8e1 (2026-07-10), conventions observed on 8.5. Renamed from `lib/messagesSysteme.ts` in 0dd3a645d.

**Revisit** Revisit when a Rocket.Chat upgrade adds system types worth their own sentence.
