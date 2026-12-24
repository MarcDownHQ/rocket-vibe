# DEC-20261224-6ddb04 A Teams invitation waiting for consent is shown

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of the Teams audit to be fixed (2026-12-23); an agent chose the wording.

**When** 2026-12-24

**What** `ThreadActivity/ConsentInvites` is a row saying who was invited and has yet to accept, by the names it carries; without names it shows nothing. A renamed member and moved messages stay hidden.

**Why** The person who invites otherwise sees nothing happen. Teams words a rename and a move from fields whose content no source at hand shows, so a guess could name the wrong person.

**Where** `crates/rv-teams/src/translate.rs#invited` `packages/provider-teams/src/translate.ts#invited` `apps/desktop/crates/rv-core/src/i18n.rs` `apps/mobile/lib/systemMessages.ts` `apps/mobile/ui/messages.ts`

**Tests** `crates/rv-teams/tests/messages.json` `apps/mobile/lib/systemMessages.test.ts`

**Evidence** The event's shape is documented by another Teams client from Teams' own code. Not seen live.

**Revisit** When a rename or a move is captured from a real meeting chat.
