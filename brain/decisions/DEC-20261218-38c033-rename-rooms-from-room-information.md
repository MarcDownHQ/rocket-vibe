# DEC-20261218-38c033 Rename rooms from their information panel

**Kind** Rule

**Status** active

**Who** The maintainer decided to allow renaming wherever the server allows it. Trimming and refusing an empty name follow the probed server behaviour.

**When** 2026-10-23

**What** The room settings editor offers a Name field whenever the server lets this user rename (`EditableSettings.name`): Rocket.Chat with `edit-room` through `roomName` (the address moves too), Mattermost and kChat a channel's display name (the address stays), Slack a channel name, Teams through its templates service; every app trims the name and refuses an empty one.

**Why** Renaming had been left out because a Rocket.Chat rename moves the room's address and every link to it; the maintainer preferred offering it where the server permits. An empty name must be refused client-side because Rocket.Chat answers 200 and changes nothing, and Mattermost stores it.

**Where** `apps/desktop/crates/rv-core/src/members.rs#renamed` `apps/desktop/crates/rv-core/src/members.rs#EditableSettings` `apps/mobile/lib/roomSettings.ts#nameEmptied` `apps/mobile/ui/roomSettingsEditor.tsx` `packages/provider-api/src/provider.ts#EditableSettings` `apps/mobile/providers/rocketchat/actions.ts` `apps/mobile/providers/mattermost/actions.ts` `apps/desktop/crates/rv-gtk/src/details/room_settings.rs` `apps/desktop/macos/Sources/RocketVibeKit/RoomModel.swift#editableSettings`

**Tests** `apps/mobile/lib/roomSettings.test.ts` `apps/mobile/providers/mattermost/rename.test.ts` `apps/mobile/providers/rocketchat/actions.test.ts` `apps/desktop/crates/rv-core/tests/members.rs` `packages/provider-slack/src/actions.test.ts` `scripts/probe-room-rename.mjs` (self-cleaning rename probe on the local Rocket.Chat and Mattermost benches)

**Evidence** Moved from brain/decisions.md, section 'Channels are renamed from their information, address included (2026-10-23)'. Commits 301a350ab, 62f61074d. Rocket.Chat and Mattermost rename probes dated 2026-10-23 in brain/architecture/rocket-chat-facts.md and mattermost-facts.md.

**Revisit** If a provider exposes the address and the display name as separate fields, or Rocket.Chat starts rejecting an empty `roomName`.
