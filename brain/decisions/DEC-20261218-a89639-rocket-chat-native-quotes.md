# DEC-20261218-a89639 Quotes use Rocket.Chat's native permalink mechanism

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in d04b9ec3e.

**When** 2026-07-17

**What** Replying with a quote sends text starting with `[ ](<server>/<path>?msg=<id>)`, which the server turns into a `message_link` attachment; the app shows that attachment as the quote and strips the prefix, nesting at most `MAX_QUOTE_DEPTH` levels; a WhatsApp reply from the same composer gives the quoted message id back to its provider.

**Why** Nothing is invented client-side, so quotes made here show in the official app and the other way round.

**Where** `apps/mobile/lib/quote.ts#quote` `apps/mobile/lib/quote.ts#messagePermalink` `apps/mobile/lib/quote.ts#isQuoteAttachment` `apps/mobile/lib/quote.ts#MAX_QUOTE_DEPTH`

**Tests** `apps/mobile/lib/quote.test.ts` `apps/mobile/lib/whatsappReply.test.ts`

**Evidence** d04b9ec3e (2026-07-17); the server hook is BeforeSaveJumpToMessage. Renamed from `lib/citation.ts` in 0dd3a645d.

**Revisit** Revisit if Rocket.Chat adds a structured quote field.
