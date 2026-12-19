# DEC-20261218-ee2372 Composer completion reads local data only

**Kind** Rule

**Status** superseded

**Who** Unknown who asked; emoji completion in 88a609470, mentions in fcccb7910.

**When** 2026-07-12

**What** Emoji and mention suggestions in the composer are pure functions over local data (standard and custom shortcodes; the room's recent authors from the database), with no `spotlight` request per keystroke; a mention is inserted as plain `@username ` for the server to parse.

**Why** REST is rate-limited (10 calls a minute), and the person mentioned is almost always in the conversation; a wider search would be a second, debounced stage.

**Where** `apps/mobile/lib/emojiCompletion.ts#completeEmoji` `apps/mobile/lib/emojiCompletion.ts#detectEmojiToken` `apps/mobile/lib/mentionCompletion.ts#completeMention` `apps/mobile/lib/mentionCompletion.ts#detectMentionToken`

**Tests** `apps/mobile/lib/emojiCompletion.test.ts` `apps/mobile/lib/mentionCompletion.test.ts`

**Evidence** 88a609470 (2026-07-11) and fcccb7910 (2026-07-12). Renamed from `lib/completionEmoji.ts` and `lib/completionMention.ts` in 0dd3a645d.

**Revisit** None; superseded by DEC-20261219-f0f1d1 (mentions now add a debounced server search).
