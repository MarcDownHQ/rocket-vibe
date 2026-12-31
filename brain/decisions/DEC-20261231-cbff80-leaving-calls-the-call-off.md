# DEC-20261231-cbff80 Leaving calls the call off

**Kind** Rule

**Status** active

**Who** The maintainer asked for Teams calls that can be relied on. The implementing agent chose how a leave is followed before the call exists.

**When** 2026-12-31

**What** Once this side leaves (closes the call window or screen, or hangs up from the notification), no later step places, joins or accepts the call, and no voice session opens or stays open for it. Waits for the socket's address, the relays, the first offer or the answer end at once. A request Teams is already answering is awaited, then the conversation it created is left. The call ends as "left", never as a failure, so no web page opens in its place. A WhatsApp call still being set up is hung up once its engine names it. Leaving never closes another call's voice session.

**Why** Closing only ended a voice session that existed. A leave during the preparation was lost, so the call went on with no window and with the microphone open. Dropping the request instead of awaiting it would lose the link needed to leave the call Teams just created.

**Where** `apps/desktop/crates/rv-core/src/voice.rs#attempt`, `apps/desktop/crates/rv-core/src/teams_call.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-core/src/whatsapp_session.rs#carry_call`, `packages/provider-api/src/calls.ts`, `packages/provider-teams/src/running.ts`, `packages/provider-teams/src/calls.ts`, `apps/mobile/lib/callAttempt.ts`, `apps/mobile/app/call/[callId].tsx`

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs`, `packages/provider-teams/src/running.test.ts`, `apps/mobile/lib/callAttempt.test.ts`

**Evidence** Desktop, against a fake calling service with slow answers: the new tests fail with the former behaviour. On an Android 16 emulator, the app answering such a service: going back during the relays opened no voice session; during the acceptance it closed the session within 0.1 s, and Teams was told as soon as it answered; hanging up from the notification did the same and closed the screen. Not run: a live Teams or WhatsApp call, a real phone, iOS. See [native calls](../architecture/native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06).

**Revisit** When the SwiftUI app shows its call window before the call is placed, which needs the same rule there.
