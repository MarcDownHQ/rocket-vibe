# DEC-20261223-16a966 Teams reactions that look the same are one reaction

**Kind** Rule

**Status** active

**Who** The maintainer reported two robots in Teams for one reaction in the apps (2026-12-23) and asked for the merge; an agent chose the tie rule.

**When** 2026-12-23

**What** Every key of a message that shows as the same code (`smilerobot`, `coolrobot` and `sadrobot` are all U+1F916, one tone of a hand, one tenant emoji's name) is one reaction, its people united without duplicates. Adding a reaction the message already carries sends the key with most people, the first on a tie, and nothing when one of them is mine; only a reaction the message does not carry goes as the table's first id. Removing takes off every such key of mine. My other skin tones are left alone. `follow` and `acks` are not reactions.

**Why** Teams counts by key and its table gives several keys one glyph, so the first id of the table made a second reaction beside the one clicked, and the display, keyed by code, kept only the last key and its people.

**Where** `crates/rv-teams/src/translate.rs#reaction_change` `crates/rv-teams/src/translate.rs#reaction_keys` `crates/rv-teams/src/service.rs#react` `packages/provider-teams/src/translate.ts#reactionChange` `packages/provider-teams/src/translate.ts#reactionKeys` `packages/provider-teams/src/outbox.ts` `packages/provider-teams/src/client.ts`

**Tests** `crates/rv-teams/tests/reactions.rs` `packages/provider-teams/src/reactions.test.ts`

**Evidence** Several ids per glyph in Microsoft's reactions reference, frozen in `crates/rv-teams/data/teams-emoticons.tsv`. How Teams' own clients join look-alike keys was not looked at.

**Revisit** If Teams merges look-alike keys itself.
