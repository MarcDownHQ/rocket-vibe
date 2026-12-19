# DEC-20261218-e8f116 Rooms and discussions are created only with a name

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 580973efe and fbe07c521 (mobile), 36895e703 (GTK) and a453f0f05 (SwiftUI).

**When** 2026-10-07

**What** The new-room and new-discussion sheets refuse an empty or blank name before sending; a discussion's name is suggested from the message's first line, it takes an optional first message, is created with `rooms.createDiscussion` from the open room or one of its messages without touching that message, the store lists the new room from its own events, and it shows in its parent as a card with its name, message count and last activity that opens it.

**Why** Rocket.Chat accepts an empty `t_name` and creates a nameless room (probed on 8.5.1, 2026-10-10), so the client must refuse it; relying on the store's live events keeps one source of truth for the room list.

**Where** `apps/mobile/app/new-room.tsx` `apps/mobile/app/new-discussion.tsx` `apps/mobile/ui/discussion.tsx` `apps/desktop/crates/rv-gtk/src/discussions.rs` `apps/desktop/crates/rv-ffi/src/rocket_chat.rs` `apps/mobile/lib/discussions.ts#suggestedName` `apps/desktop/macos/Sources/RocketVibe/Discussions.swift#NewDiscussionSheet`

**Tests** `apps/mobile/lib/discussions.test.ts` `apps/desktop/crates/rv-gtk/src/smoke/rocket_chat.rs`

**Evidence** Commits 580973efe (2026-10-07, room creation), fbe07c521 (2026-10-10, mobile discussions), 36895e703 (GTK, 2026-10-10) and a453f0f05 (SwiftUI); probe of rooms.createDiscussion on 8.5.1 (2026-10-10) recorded in brain/architecture/rocket-chat-facts.md ("Discussions"); brain/features/discussions.md. On the desktop the smoke step against a real server is the only test.

**Revisit** If Rocket.Chat starts refusing empty discussion names itself.
