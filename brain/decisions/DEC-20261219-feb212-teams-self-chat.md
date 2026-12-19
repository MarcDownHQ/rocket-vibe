# DEC-20261219-feb212 The Teams chat with myself is a room

**Kind** Rule

**Status** active

**Who** The maintainer reported Teams notes missing from the room list; an agent found the self chat dropped and chose to list it under the user's own name (Claude, branch `fix/teams-messages`).

**When** 2026-12-19

**What** `48:notes`, the chat service's `streamofnotes` thread, is listed as a direct room with me, named after me, while every other `48:` conversation stays out; a live event naming a `19:teamsstream_notes_…` conversation is filed under `48:notes`.

**Why** The chat service lists it like any chat and Teams shows it as "<me> (You)"; the earlier rule skipped every id not starting with `19:`, written before the self chat's id was known.

**Where** `crates/rv-teams/src/translate.rs#SELF_CHAT` `crates/rv-teams/src/translate.rs#listed_chat` `crates/rv-teams/src/translate.rs#chat_room` `crates/rv-teams/src/translate.rs#conversation_of` `packages/provider-teams/src/translate.ts#SELF_CHAT` `packages/provider-teams/src/translate.ts#listedChat` `packages/provider-teams/src/translate.ts#chatRoom`

**Tests** `crates/rv-teams/src/translate.rs#my_chat_with_myself_is_listed_under_my_name`; `packages/provider-teams/src/translate.test.ts`

**Evidence** Read-only probe, 2026-12-19: `GET users/ME/conversations` lists `48:notes` past its first page, `threadType` `streamofnotes`, `originalThreadId` a `19:teamsstream_notes_…@thread.v2`, 6 messages readable through the usual messages route; brain/architecture/teams.md.

**Revisit** When the live mapping is seen on a pushed event (not yet observed here) or Teams gives the self chat another id.
