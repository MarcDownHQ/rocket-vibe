# DEC-20261218-59ce97 Mentions the server does not vouch for render as typed

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in c9687f1ef.

**When** 2026-10-28

**What** message-parser marks every `@word` and `#word` as a mention; on Rocket.Chat the app turns those the server did not resolve (absent from the message's mentions or channels) back into plain text before rendering.

**Why** Otherwise any word after an @ looks like a link to a person or room that does not exist.

**Where** `apps/mobile/lib/vouchedMentions.ts#unvouchedMentionsAsText` `apps/mobile/lib/vouchedMentions.ts#vouchedRocketChatMd` `crates/rv-provider/src/text.rs#unvouched_mentions_as_text`

**Tests** `apps/mobile/lib/vouchedMentions.test.ts` `crates/rv-provider/src/text.rs`

**Evidence** c9687f1ef (2026-10-28), test cc2b5b9af.

**Revisit** Revisit if message-parser starts checking mentions against the server.
