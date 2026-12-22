# DEC-20261218-88afb3 The account's threads replace the room list

**Kind** Rule

**Status** active

**Who** Unknown who chose the layout; implemented by an agent (2026-11-07).

**When** 2026-11-07

**What** The Threads view swaps the sidebar's room list for its own list and opens a thread in the content pane with the existing thread page and composer; a thread opened from the list opens its room through `open_room_unread` so the room is not read, and a Mattermost channel view sends `collapsed_threads_supported: true`.

**Why** List and thread stay side by side, as kChat's web app shows them, at no new layout on any app. Reading on entry would clear the unread of a channel nobody looked at, and without the flag reading a channel empties the Unread tab.

**Where** `apps/desktop/crates/rv-core/src/session.rs#open_room_unread` `apps/desktop/crates/rv-gtk/src/thread_inbox.rs` `apps/desktop/crates/rv-core/src/mattermost/actions.rs` `apps/mobile/providers/mattermost/actions.ts` `apps/mobile/app/thread-inbox.tsx` `apps/web/src/ui/thread-inbox.tsx` `apps/desktop/macos/Sources/RocketVibe/ThreadInbox.swift` `apps/web/src/thread-inbox.css` `apps/mobile/ui/threadInbox.ts#useThreadRead` `apps/mobile/app/thread/[id].tsx`

**Tests** `apps/desktop/crates/rv-core/tests/session_backends.rs` `apps/mobile/providers/mattermost/threads.test.ts` `apps/desktop/macos/Tests/RocketVibeKitTests/ThreadInboxTests.swift` `apps/web/tests/thread-inbox.mjs` `apps/web/tests/thread-inbox.test.ts`

**Evidence** Moved from brain/decisions.md, section 'The account's threads replace the room list (2026-11-07)'. Commit 4e4d9e628.

**Revisit** If a wide layout gains a third pane for threads.
