# DEC-20261219-ab2e4f Teams group chats offer an "Everyone" mention

**Kind** Rule

**Status** active

**Who** The maintainer asked for the provider's whole-room mention in the completion (2026-12-19); the implementing agent chose the typed word and the room rule.

**When** 2026-12-19

**What** In a Teams group or meeting chat (`19:…@thread.v2`, not a channel nor a one-on-one chat) `@` completion offers `Everyone` first, before the members, as Teams does. A typed `@Everyone` is sent as one `<span itemtype="http://schema.skype.com/Mention" itemid=N>Everyone</span>` and the mention `{"@type": ".../Mention", itemid: N, mri: <chat id>, mentionType: "everyone", displayName: "Everyone"}`. Channels get no such entry (their `@channel` / `@team` shapes were not probed).

**Why** Teams notifies the whole chat only for that mention type; plain `@all` text notifies nobody there.

**Where** `crates/rv-teams/src/translate.rs#everyone_room` `crates/rv-teams/src/translate.rs#EVERYONE` `crates/rv-teams/src/compose.rs#compose_message` `apps/desktop/crates/rv-core/src/session.rs#special_mentions` `packages/provider-teams/src/translate.ts#EVERYONE` `packages/provider-teams/src/compose.ts#composeMessage` `packages/provider-teams/src/index.ts`

**Tests** `crates/rv-teams/src/compose.rs` (test everyone_is_mentioned_in_group_chats_only) `apps/desktop/crates/rv-core/src/completion.rs` `packages/provider-teams/src/provider.test.ts`

**Evidence** Messages Teams web sent with an "everyone" mention, read on 2026-12-19 (one span, the chat's thread id as MRI, the client's localized word as display name); recorded in brain/architecture/teams.md.

**Revisit** When channel-wide mentions are probed.
