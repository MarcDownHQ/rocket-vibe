# DEC-20261218-c7f2c3 Stars, reactions and follows are judged for me at display time

**Kind** Rule

**Status** active

**Who** Unknown who asked; reactions in 592f95334, marks in 8fb4b6949.

**When** 2026-09-29

**What** Stars (uids), reactions (usernames per shortcode) and thread followers keep the server's member lists as stored and are judged for the session user when shown; after a successful pin, star or follow the app writes the new mark itself, because `chat.pinMessage` does not broadcast the pinned message.

**Why** The rows stay a faithful copy of the server document, valid for any account opening that database, while an action without a broadcast would otherwise not show until the next catch-up.

**Where** `apps/mobile/lib/marks.ts#starredAfter` `apps/mobile/lib/marks.ts#starredBy` `apps/mobile/lib/marks.ts#followedBy` `apps/mobile/lib/reactions.ts#reactionList`

**Tests** `apps/mobile/lib/marks.test.ts` `apps/mobile/lib/reactions.test.ts`

**Evidence** Reactions 592f95334 (2026-07-31), pinned and starred state 8fb4b6949 (2026-09-29); the missing pin broadcast was probed on 8.5. Renamed from `lib/marques.ts` in 0dd3a645d.

**Revisit** Revisit if Rocket.Chat broadcasts pins or stores reactions by uid.
