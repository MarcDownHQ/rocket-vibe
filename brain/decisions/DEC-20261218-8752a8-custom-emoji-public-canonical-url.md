# DEC-20261218-8752a8 Custom emoji resolve from the server list by canonical name

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in f23c9dd5c.

**When** 2026-07-11

**What** A shortcode renders as a Unicode glyph, else as the server's custom emoji from `emoji-custom.list` (kept per account and restored from the store), else as literal `:name:`; the image URL is built from the canonical name, and is requested without credentials.

**Why** Parsed markdown carries a custom emoji like an unknown shortcode; `/emoji-custom/<alias>` answers a fallback SVG and the route is public, as probed on 8.5.

**Where** `apps/mobile/lib/customEmojis.ts#customEmojiUrl` `apps/mobile/lib/customEmojis.ts#syncCustomEmojis` `apps/mobile/lib/customEmojis.ts#restoreCustomEmojis`

**Tests** `apps/mobile/lib/customEmojis.test.ts`

**Evidence** f23c9dd5c (2026-07-11). Renamed from `lib/emojisCustom.ts` in 0dd3a645d.

**Revisit** Revisit if Rocket.Chat protects custom emoji files or serves aliases.
