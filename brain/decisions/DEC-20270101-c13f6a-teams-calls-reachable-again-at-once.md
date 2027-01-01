# DEC-20270101-c13f6a Teams calls reach the app again at once, or the app says they do not

**Kind** Rule

**Status** active

**Who** The maintainer wants to rely on the app instead of the web client for Teams calls (2026-12-31). The implementing agent chose the waits, the words and where they show.

**When** 2027-01-01

**What** A lost calls socket is asked for again within 1 s, then after 2, 4, 8, 15 and 30 s, each wait up to a fifth longer. The count starts again once a socket held for 60 s, and an account that reconnects ends the wait. A calls socket about to expire is closed only after the next one is registered, under the same endpoint id. When calls have been out of reach for 30 s while the account is connected, its place in the room list says "Calls are not reaching this app".

A call never uses the address of a closed socket: placing waits for the next one. When the address changes during a call, its leg and its conversation are each told, again after 1, 2, 4, 8 and then every 15 s until they take it. A 404 or 410 ends the retries.

**Why** A fixed 20 s wait followed every loss, the planned end of a socket included, and a call rung in that time was missed without a word. A change of address refused once was never told again, so the call's later events went to a dead address.

**Where** `crates/rv-teams/src/live.rs#CALLS_RETRY`, `crates/rv-teams/src/live.rs#tell_reach`, `crates/rv-teams/Cargo.toml`, `apps/desktop/crates/rv-core/src/session.rs#calls_lost`, `apps/desktop/crates/rv-core/src/teams/sync.rs#set_socket`, `apps/desktop/crates/rv-core/src/teams_call/running.rs#tell_route`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-ffi/src/lib.rs#calls_lost`, `apps/desktop/crates/rv-gpui/src/sidebar.rs`, `apps/desktop/crates/rv-gpui/src/window.rs`, `apps/desktop/crates/rv-gtk/src/chat.rs#show_connection`, `apps/desktop/crates/rv-gtk/src/window.rs`, `apps/desktop/macos/Sources/RocketVibe/ChatView.swift`, `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`, `packages/provider-teams/src/trouter.ts#callsPause`, `packages/provider-teams/src/running.ts#tellRoute`, `packages/provider-teams/src/index.ts`, `packages/provider-api/src/provider.ts`, `apps/mobile/app/index.tsx`, `apps/mobile/ui/messages.ts`, `apps/web/src/native-strings.generated.json`

**Tests** `crates/rv-teams/src/live.rs`, `apps/desktop/crates/rv-core/tests/teams_socket.rs`, `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/crates/rv-core/tests/common/mod.rs`, `packages/provider-teams/src/trouter.test.ts`, `packages/provider-teams/src/running.test.ts`

**Evidence** Real sockets against a local stand-in for Trouter, its registrar and the calling service. With calls refused from the loss on, the desktop session asked again after 0.9, 3.1, 7.4 and 15.9 s and said calls were lost at 30.0 s. Asked to reconnect, it had them back at once. The words were seen in the GPUI window and on an Android emulator, turned on by hand. GTK, SwiftUI and iPhone: compiled, not run. Not run against Teams: whether it rings again after a late registration, and whether it keeps two sockets of one endpoint open at once, are unknown.

**Revisit** If a live account shows that Trouter closes the first socket as soon as the second one is allocated, or rings both.
