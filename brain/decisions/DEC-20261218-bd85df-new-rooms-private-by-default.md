# DEC-20261218-bd85df New conversations start from one place and new rooms are private by default

**Kind** Rule

**Status** active

**Who** unknown, implemented in 94f529a7a (New conversation) and 1d58555c4 (room creation).

**When** 2026-10-13

**What** "New conversation" finds people and public channels on any account and opens a DM, joins a channel or starts a group DM where the server opens them; creating a room asks a name, Private switched on by default and a voice channel only where the server offers voice, for a Vibez room as for a Rocket.Chat channel or private group, and the name goes as typed for the server's own rule to judge.

**Why** A room created by mistake as public is visible to the whole workspace at once, while a private one can be opened later; letting the server judge the name avoids drifting from `UTF8_Channel_Names_Validation`, whose refusal the app shows by its catalog key.

**Where** `apps/desktop/crates/rv-gtk/src/new_channel.rs` `apps/desktop/crates/rv-gtk/src/spotlight.rs` `apps/web/src/new-conversation.ts#gtkNewConversation` `apps/desktop/macos/Sources/RocketVibe/NewGroup.swift` `apps/desktop/macos/Sources/RocketVibe/NewRoom.swift`

**Tests** `apps/desktop/crates/rv-core/tests/channels.rs`

**Evidence** Commits 94f529a7a (2026-09-24, New conversation) and 1d58555c4 (2026-10-13, create Rocket.Chat channels and private groups). brain/features/room-list.md, entries "New conversation" and "Creating a Rocket.Chat channel"; brain/architecture/rocket-chat-facts.md fact "Creating rooms" (probed 2026-10-13). The private default is not covered by a test; channels.rs covers creation and refusals.

**Revisit** If users mostly create public rooms, or a server starts validating names in a way the app must mirror.
