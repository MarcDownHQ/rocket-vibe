# DEC-20261220-c29a10 Expand one video in a call

**Kind** Rule

**Status** active

**Who** The maintainer requested a way to enlarge a camera or screen share and hide other participants. The implementing agent chose to reuse the existing viewers.

**When** 2026-12-20

**What** Offer the selected camera or screen by itself, fitting the entire picture. Tap on mobile or use the expand button or double click on desktop and web. Restore the group when the selected camera stops. The native SwiftUI call expands within its window.

**Why** Other participants take space needed to read a presentation or see detail in a camera feed. This is a viewing choice and leaves the outgoing tracks alone.

**Where** `apps/desktop/crates/rv-gtk/src/chat_voice.rs` `apps/desktop/crates/rv-gtk/src/native_call.rs` `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift` `apps/desktop/macos/Sources/RocketVibe/Voice.swift` `apps/mobile/ui/voice.tsx` `apps/web/src/extra.css` `apps/web/src/voice.ts` `apps/web/dist/assets/*` `apps/web/dist/index.html` `apps/web/dist/sw.js`

**Tests** `apps/desktop/crates/rv-gtk/src/chat_voice.rs` `apps/web/tests/voice.mjs`

**Evidence** The existing voice stage already displays a shared screen by itself in Vibez rooms.

**Revisit** When concurrent shares or pinned layouts require a choice of several tracks.
