# DEC-20261218-2efe1b Emoji shortcodes are resolved on the client from a generated table

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in 35984fe63 (mobile) and 6e536ad47 (desktop).

**When** 2026-07-10

**What** Rocket.Chat 8.5 leaves `:smile:` as a shortcode in its parsed message (`{type: EMOJI, shortCode}`) and sends no glyph, so the apps turn shortcodes into Unicode themselves from one 6222-entry table extracted from emoji-toolkit 10.0.0 (its MIT JSON, the shortnames Rocket.Chat uses), frozen in the repo, regenerated deterministically and never edited by hand; the system font draws the characters (custom emoji as images) in messages, the picker that takes the keyboard's place, the reaction pills and the who-reacted sheet, the TypeScript copy is an ASCII string of code points parsed on first use, and a server custom emoji stays out of the table on purpose.

**Why** The server does not ship the mapping its own web client uses; JoyPixels artwork is under a restrictive licence, so shipping no image keeps the apps small and the licence clean and the dependency development-only, and a lazily parsed string costs less at start-up than 6222 object properties.

**Where** `crates/rv-provider/src/emoji.rs` `crates/rv-provider/data/emojis.tsv` `packages/provider-api/src/emojis.ts#unicodeOfShortcode` `packages/provider-api/src/emojis.ts#shortcodeOfUnicode` `packages/provider-api/src/emojis.generated.ts` `apps/mobile/scripts/generate-emojis.mjs` `apps/mobile/ui/emojiPicker.tsx#useEmojiPanel` `apps/mobile/ui/emojiImage.tsx#ReactionEmoji` `apps/mobile/app/reactions.tsx`

**Tests** `packages/provider-api/src/emojis.test.ts` `crates/rv-provider/src/emoji.rs` `apps/mobile/lib/emojiCompletion.test.ts` `apps/mobile/lib/customEmojis.test.ts`

**Evidence** Commits 35984fe63 (mobile table, 2026-07-10), a4300dc3a (picker, 2026-07-12), 6e536ad47 (desktop table, 2026-09-24), 44f935a56 (custom catalogue, 2026-10-03), bd12da39a (who reacted, 2026-10-17); the generated module's header names the source and the reasons; brain/features/emoji.md. No legacy decision entry.

**Revisit** If Rocket.Chat starts sending glyphs, or emoji-toolkit renames shortnames or the server's emoji set moves away from it.
