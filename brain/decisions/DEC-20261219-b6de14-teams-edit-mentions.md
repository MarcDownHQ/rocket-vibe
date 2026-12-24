# DEC-20261219-b6de14 An edit shows mentions as the server needs them back

**Kind** Rule

**Status** active

**Who** The maintainer reported a Teams edit showing a mention as the person's id and asked for the same class of bug to be fixed on the other servers; an agent chose the spelling rule (Claude, branch `fix/teams-messages`).

**When** 2026-12-19

**What** A Teams message's edit starts from its text with each mention token spelled `@<name>` when that name, sent back, names that person alone, else the token stays; before the edit is sent, the people the current message mentions are learned from its spans, so a name or a token goes out as Teams mention spans and `properties.mentions`. On Slack, an outgoing `@<user id>` (how a mention of someone unnamed reads) stays the mention `<@id>`. Rocket.Chat and Mattermost edit `@username`, already their mention.

**Why** The stored text writes a Teams mention as `@<object id>` so the renderer reads it whole; an edit box is typed by a person, who knows names, and the composer already turns `@Name` into a mention when the directory knows it.

**Where** `crates/rv-teams/src/translate.rs#editable` `crates/rv-teams/src/translate.rs#learn_mentioned` `crates/rv-teams/src/service.rs#edit` `apps/desktop/crates/rv-core/src/session.rs#edit_text` `apps/desktop/crates/rv-gtk/src/chat.rs#edit_text` `apps/desktop/crates/rv-gtk/src/message_list.rs#start_edit_with` `apps/desktop/crates/rv-ffi/src/people.rs#edit_text` `apps/desktop/macos/Sources/RocketVibeKit/RoomModel.swift` `packages/provider-teams/src/translate.ts#editableText` `packages/provider-teams/src/outbox.ts` `apps/mobile/app/message-actions.tsx` `crates/rv-slack/src/translate.rs#slack_user_id` `packages/provider-slack/src/translator.ts`

**Tests** `crates/rv-teams/src/compose.rs#an_edit_shows_mentions_by_name_and_sends_them_back_as_mentions`; `packages/provider-teams/src/translate.test.ts`; `crates/rv-slack/src/translate.rs#outgoing_markdown_becomes_mrkdwn`; `packages/provider-slack/src/actions.test.ts`

**Evidence** User report, 2026-12-19 (an edit box showing `@<uuid>`); brain/architecture/teams.md, Rooms, history, reads.

**Revisit** When Teams' edit is probed to replace other properties (files, quoted messages) and needs them carried over.
