# DEC-20261223-c1fbeb A Teams call follows its merge, its transfer and its other devices, and tells its microphone

**Kind** Rule

**Status** active

**Who** The maintainer reported on 2026-12-23 that a merge started by someone else and a move to another device were not followed, then asked for every finding of the correctness audit to be fixed. The implementing agent chose the messages, delays and counts below from that audit.

**When** 2026-12-23

**What** On GTK, SwiftUI and mobile, one voice session carries whatever call Teams moves the person to:
- **merged into another call** (`call/replacement/`): the call that replaces it is attached to and answered on a new connection, the old call is left once the new one took the answer, and a refused merge leaves the running call as it was;
- **taken over on another device** (subcode 5027, whatever name the end carries): the call closes here with "answered on another device" and no `leave` is sent, which would end it there;
- **transferred** (`callTransfer`): accepted, the target called on a new connection while the running call carries on, the transfer completed and the old call left once the target takes it (480 unanswered, 500 when it could not be placed);
- **an early answer** (`mediaAnswer` before `callAcceptance`, not from the media server) is kept until the person picks up, the call ringing until then, and a call everyone rung turns down stops ringing;
- **the microphone's state** is told with `updateEndpointState` at the start and on each change, each state twice more after it since Teams drops the first; `serverMuted` turns the microphone off here, and turning it on asks the `unmute` link first;
- **offers**: unanswered for 35 s or crossed (491), one goes out again after 0.2 to 1.5 s, three times at most; one this side cannot answer is refused with 488; `updateMediaDescriptions` is told again after 406 and 491;
- **this endpoint missing from a roster** ends the call only when its call leg answers 404, 406 or 410, as a roster push may name only what changed;
- **a push that a call moved or ended** stops only the ring its `correlationId` names, any ring when it names none, and one naming the running call's conversation ends it, 5 s after its answer at the earliest;
- the ringing prompt keeps its answer when attaching fails, and drops it once the call was declined, taken elsewhere or over.

The calling token is taken once and kept until it expires, renewed once on a 401, and a refusal carries its HTTP status.

**Why** A merge left the person alone in a call that had ended. A move to another device left the window open, or hung up the other device. Other people saw the microphone on while it was muted. A ringing client that prepared its answer stopped the ringback before anyone picked up. A crossed offer lost the camera or the share.

**Where** `apps/desktop/crates/rv-core/src/teams_call.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-core/src/session.rs#teams_answerable`, `apps/desktop/crates/rv-core/src/voice.rs#new_offer`, `apps/desktop/crates/rv-voice-protocol/src/lib.rs#NewOffer`, `apps/desktop/voice/src/call.rs#offer_anew`, `apps/desktop/voice/src/main.rs`, `crates/rv-teams/src/calling.rs`, `crates/rv-teams/src/frames.rs#Answering`, `crates/rv-teams/src/auth.rs#calling`, `crates/rv-teams/src/service.rs`, `packages/provider-teams/src/calling.ts`, `packages/provider-teams/src/running.ts`, `packages/provider-teams/src/calls.ts`, `packages/provider-teams/src/trouter.ts`, `packages/provider-teams/src/index.ts`, `packages/provider-api/src/calls.ts#ExternalCallEngine`, `apps/mobile/lib/callRing.ts`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/modules/voice/index.ts`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/JitsiCall.kt#newOffer`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceEngine.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt`, `apps/mobile/modules/voice/ios/PeerCall.swift#newOffer`, `apps/mobile/modules/voice/ios/VoiceModule.swift`

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs`, `packages/provider-teams/src/running.test.ts` (each case above against a fake calling service), `packages/provider-teams/src/calling.test.ts`, `packages/provider-teams/src/calls.test.ts`, `apps/mobile/lib/callRing.test.ts`, `crates/rv-teams/src/calling.rs`, `crates/rv-teams/src/frames.rs`, `crates/rv-teams/examples/teams-echo.rs`

**Evidence** The behaviour of other open clients, read for message shapes only with no code copied. Not yet run against Teams.

**Revisit** After a live merge, transfer, move to another device and organizer mute, listed in brain/architecture/native-calls.md (Teams calls that move).
