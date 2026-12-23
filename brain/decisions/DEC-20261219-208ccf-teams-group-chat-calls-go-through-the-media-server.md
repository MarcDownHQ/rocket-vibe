# DEC-20261219-208ccf A Teams group chat's call is carried like a channel's, through the media server

**Kind** Rule

**Status** active

**Who** The maintainer reported a group chat's call opening Teams' page and shared screens no longer showing in Teams calls (2026-12-19). The implementing agent chose the join order, the retired-screen rule, and, on the coordinator's relay of a clean-room review of other clients, the signalling copy of video requests and the call leg keep-alive.

**When** 2026-12-19

**What** In a group chat, a call card's Join (`Target::Join`), the call button (`Target::Room`) and a ring answered (`Target::Incoming`) join the call running in the thread (`awareness_conversationLiveState` `Active`, its `groupCallInitiator` as organizer) as a channel's call is joined; with none running the call button places one ringing the chat's people with the group layout (data channel, five video sections, media descriptions), and a Join fails. Each video source request goes on the data channel and to the call leg's `controlVideoStreaming` link when Teams gives one. The call leg is posted `callParticipantUpdate` every 0.9 of `callKeepAliveInterval` and at least once a minute, 5 s after a failure. In a 1:1 call the other side's screen section is hidden only after the roster told that share live and then not live; a roster that never told it live hides nothing.

**Why** A group chat's call is multi-party: its media server sends no video until asked, so carried the 1:1 way it showed no shared screen, and its Join went to Teams' page. The roster filter of 2026-12-15 hid a 1:1 share whenever the roster listed the screen without saying it was live. Without the keep-alive a call ends at the interval, about 45 minutes.

**Where** `crates/rv-teams/src/calling.rs#running_call`, `crates/rv-teams/src/calling.rs#control_video`, `crates/rv-teams/src/calling.rs#keep_alive_every`, `crates/rv-teams/src/datachannel.rs#request`, `apps/desktop/crates/rv-core/src/teams_call.rs#place_teams_call`, `apps/desktop/crates/rv-core/src/teams_call/running.rs#Retired`, `apps/desktop/crates/rv-core/src/teams_call.rs#route`, `packages/provider-teams/src/calling.ts#runningCall`, `packages/provider-teams/src/running.ts#RetiredScreens`, `packages/provider-teams/src/running.ts#keepAliveMs`, `packages/provider-teams/src/calls.ts#teamsCalls`, `packages/provider-teams/src/datachannel.ts`

**Tests** `crates/rv-teams/src/calling.rs` (a group chat's running call, keep-alive cadence, the video request to the call leg), `apps/desktop/crates/rv-core/src/teams_call.rs` (only a share the roster saw stop retires its section), `packages/provider-teams/src/calling.test.ts` (the same, and a group chat's call placed through the media server)

**Evidence** Teams' web calling bundle reads `groupCallInitiator` and `conversationUrl` from a thread's active call to join it; brain/architecture/native-calls.md (group call captures are calls of a group chat). Not yet run against Teams: whether the conversation service resolves a group chat's call from its initiator as organizer, whether the leg takes the signalling video request, and the keep-alive body.

**Revisit** After a live group chat call with a shared screen, or a capture of Teams' web client joining one.
