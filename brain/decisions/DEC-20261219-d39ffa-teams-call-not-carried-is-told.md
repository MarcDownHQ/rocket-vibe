# DEC-20261219-d39ffa A Teams call the app cannot carry is told, never opened in a page

**Kind** Rule

**Status** active

**Who** The maintainer objected to a Teams call card's Join opening a Teams page beside the chat (2026-12-19); the coordinating agent asked for the native path first and, failing it, a message with an "Open in Teams" link to the browser. The implementing agent chose a dialog on desktop and a screen message on Android. On 2026-12-19 the maintainer confirmed the browser link over an error alone or the embedded page, and required that native calls always work: reaching this fallback is a bug to fix, not a supported path.

**When** 2026-12-19

**What** Every Teams call (started, joined from a call card, answered from a ring) goes to the native call first. When it cannot run natively (no voice engine, no socket route, no running call to join, Teams refusing the join), the app explains the failure and offers a link in the system browser when one is available. The original implementation used a dialog on GTK and SwiftUI and a message on Android. DEC-20270101-def6dc, DEC-20270101-6bb0bb and DEC-20270101-715ca8 describe the later mobile, GPUI, GTK and SwiftUI retry controls. Teams pages stay outside the app. Other providers’ call windows are unchanged.

**Why** The window could never be signed in (the FOCI exchange to Teams' web client is refused, see DEC-20261218-b82117), so it only showed Teams' splash logo; ROADMAP §4.2 allows no WebView beyond its bounded exceptions.

**Where** `apps/desktop/crates/rv-gtk/src/call_window.rs#teams_elsewhere`, `apps/desktop/crates/rv-gtk/src/chat.rs#open_call_in`, `apps/desktop/crates/rv-gtk/src/chat_call_ring.rs#accept_call`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-ffi/src/jitsi_call.rs#retry_teams`, `apps/desktop/crates/rv-ffi/src/lib.rs#join_teams_call`, `apps/desktop/macos/Sources/RocketVibe/CallWindow.swift`, `apps/desktop/macos/Sources/RocketVibe/RoomView.swift`, `apps/desktop/macos/Sources/RocketVibe/Voice.swift`, `apps/desktop/macos/Sources/RocketVibe/RocketVibeApp.swift`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/lib/call.ts#placeNative`, `apps/mobile/ui/messages.ts`, `packages/provider-api/src/calls.ts`

**Tests** No test opens the dialog; the routing it guards is covered by `packages/provider-teams/src/calling.test.ts` (thread calls) and `crates/rv-teams/src/calling.rs` (the running call of a thread).

**Evidence** A screenshot of 2026-12-19 showed a group chat's call card Join opening Teams' page in a Chromium app window that stayed on Teams' logo: `open_call_in` sent any Join outside a channel or meeting chat to `open_teams_page`.

**Revisit** Whenever the fallback is reached: each case is a native gap to close. Also if Teams' web client can be signed in from the app's own tokens.
