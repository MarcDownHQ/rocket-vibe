# DEC-20261218-2fd656 Ctrl+K is the room switcher

**Kind** Rule

**Status** active

**Who** The maintainer decided, for GTK and then the web.

**When** 2026-10-10

**What** Ctrl+K opens the room switcher (Cmd+K on SwiftUI as a menu command, and on the web); the GTK composer's link shortcut moved to Ctrl+Shift+K and the web's New conversation stays on the plus menu.

**Why** Rocket.Chat's, Mattermost's, Slack's and Element's clients all open their switcher on Ctrl+K.

**Where** `apps/desktop/crates/rv-gtk/src/switcher.rs`; `apps/desktop/crates/rv-gtk/src/chat.rs`; `apps/desktop/macos/Sources/RocketVibe/RoomSwitcher.swift`; `apps/web/src/room-match.ts#matchRooms`; `apps/web/src/panel-actions.ts#roomSwitcher`.

**Tests** `.github/workflows/desktop.yml`. `apps/web/tests/room-match.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Recorded in 79efe4bc9. No dedicated test.

**Revisit** If a platform reserves Ctrl+K.
