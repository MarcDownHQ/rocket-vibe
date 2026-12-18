# DEC-20261218-396517 Notes open beside the conversation as a history state

**Kind** Rule

**Status** active

**Who** The maintainer decided notes are not a modal (2026-11-06).

**When** 2026-11-06

**What** Opening notes hides the room list and shows them next to the conversation; back and forward walk those states like rooms, Close pushes a state rather than popping one, notes do not follow to another room (an unsaved edit waits in memory), a phone keeps a full screen, and the toolbar writes standard markdown rather than the composers' `*` and `~`.

**Why** Side by side keeps the conversation visible while editing; pushing on Close means Close and back never disagree about forward; standard markdown is what Teams' notes reader understands (it reads `*` as italic and `~` as nothing).

**Where** `apps/desktop/crates/rv-gtk/src/notes.rs` `apps/desktop/crates/rv-gtk/src/chat.rs#NotesPanel` `apps/desktop/macos/Sources/RocketVibe/NotesView.swift` `apps/mobile/app/notes.tsx`

**Tests** `apps/desktop/macos/Tests/RocketVibeKitTests/WorkflowsTests.swift` `.github/workflows/desktop.yml`

**Evidence** Moved from brain/decisions.md, section 'Notes open beside the conversation, as a state of the history (2026-11-06)'. Commit 08179f9b4. No dedicated test of the pane history; the desktop workflow runs the GTK suite.

**Revisit** If a phone layout gains a second pane, or users ask for notes that follow across rooms.
