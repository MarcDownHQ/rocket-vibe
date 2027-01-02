# DEC-20270102-42347d Stop sharing when the other person puts a Teams call on hold

**Kind** Rule

**Status** active

**Who** The maintainer requires reliable Teams calling and screen sharing. The implementing agent chose the roster and playback indicators, the hold status and the meeting label.

**When** 2027-01-02

**What** Stop an outgoing one-to-one share on a remote hold, show the hold until resume and require a new share afterwards. A held participant in a meeting only gets a label.

**Why** A hosted call may keep its media sections active throughout a hold. Continuing capture while the other person is away risks exposing a screen on resume. Mute or an incomplete roster alone cannot establish a hold.

**Where** `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-ffi/src/jitsi_call.rs`, `apps/desktop/crates/rv-gpui/src/native_call.rs`, `apps/desktop/crates/rv-gtk/src/native_call.rs`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/ui/messages.ts`, `crates/rv-teams/src/calling.rs`, `crates/rv-teams/examples/teams-echo.rs`, `packages/provider-api/src/calls.ts`, `packages/provider-teams/src/calling.ts`, `packages/provider-teams/src/calling.test.ts`, `packages/provider-teams/src/running.ts`

**Tests** `packages/provider-teams/src/running.test.ts`, `apps/desktop/crates/rv-core/tests/teams_call.rs`, `packages/provider-teams/src/calling.test.ts`, `crates/rv-teams/src/calling.rs`

**Evidence** Simulated Teams callbacks exercise offers, explicit playback completion, inactive and mixed device audio, bots, resumed audio and meeting participants. Live verification remains open.

**Revisit** Check the ordering of offers, roster updates and playback completion during repeated holds with Teams on desktop, web and phone.
