# DEC-20261224-222092 Teams group mentions keep their whole name

**Kind** Rule

**Status** active

**Who** The maintainer reported "Tout le monde" highlighted on its first word only (2026-12-24). The implementing agent chose the representation.

**When** 2026-12-24

**What** A Teams mention of the whole chat, a team, a channel or a tag is stored in the message's text as `@`, U+2060, the name, U+2060. The whole chat is always named `Everyone`. Desktop and mobile show it as one highlighted mention that opens no profile and counts as a mention of me. Edits, copies and notifications leave the joiners out. `@channel` is shown the same way as `@all` and `@here`.

**Why** Mentions end at the first space, so only "Tout" was one, and a room notifying on mentions stayed silent. A token named by the directory, as for people, would show an id after a restart: nothing reads these names again.

**Where** `crates/rv-teams/src/translate.rs#GROUP_MARK` `packages/provider-api/src/mentions.ts` `packages/provider-teams/src/translate.ts` `packages/provider-teams/src/compose.ts` `packages/provider-teams/src/index.ts` `apps/desktop/crates/rv-core/src/parse.rs` `apps/desktop/crates/rv-core/src/markdown.rs` `apps/desktop/crates/rv-core/src/notify.rs` `apps/mobile/lib/markdown.ts` `apps/mobile/lib/activityFeed.ts` `apps/mobile/ui/markdown.tsx`

**Tests** `crates/rv-teams/src/translate.rs` `packages/provider-teams/src/translate.test.ts` `apps/mobile/lib/markdown.test.ts` `apps/mobile/lib/activityFeed.test.ts`

**Evidence** Read on 2026-12-24 in the maintainer's account: `everyone` is one span with the sender's localized words, `team` one span per word with the team's thread id. The Teams web client shows its own word for everyone.

**Revisit** When a `channel` or `tag` mention is probed, above all for tags the account is not in.
