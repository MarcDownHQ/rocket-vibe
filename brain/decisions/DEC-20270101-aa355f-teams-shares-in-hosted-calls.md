# DEC-20270101-aa355f Shares in a hosted Teams call play, both ways

**Kind** Rule

**Status** active

**Who** The maintainer: screen sharing has to work both ways in Teams calls (2026-12-31). The implementing agent chose the waits and how the server's wishes are read.

**When** 2027-01-01

**What** In a call Teams' media server carries, the other person's share is asked for again after 2, 4 and 8 s, then every 15 s, until a picture of it is decoded, and again when its packets bring no picture for 5 s. Nothing at all coming is a still screen, not a freeze. The data channel and the call's link each carry the request, and a refusal of one does not stop the other. The newest sharer takes the section from the one before.

This side's share follows what the media server takes of it, whether pushed or said on the data channel: at most that size, rate and bitrate. A zero pauses it without ending the share. A complete picture goes out on the first wish, on one that changes, and whenever the server asks, no closer than 0.5 s. A bitrate is read as kbit/s, the lower of the two readings known. A wish for the camera is not followed.

On mobile the last picture of a still screen goes again every second, since the system gives none and whoever joins then would see nothing.

Each message on the data channel carries its number on the two bytes before the count of the frames still to come, high byte first. A message in several frames is put together.

A new offer of this side's waits for its answer on a new connection to leave first, so that it always carries an address.

On iPhone the engine tells no media figures, so the other person's share is asked for once.

**Why** A share was asked for once and a lost request left the stage dark. The app told Teams it follows the server's wishes and ignored them, so someone who joined during a share could see nothing for long. The message number was written one byte late and low byte first, so from the 257th message, some 4 minutes into a call, each claimed that another followed.

**Where** `crates/rv-teams/src/datachannel.rs`, `crates/rv-teams/src/calling.rs#Wishes`, `crates/rv-teams/src/sdp.rs#own_stream`, `crates/rv-teams/examples/teams-echo.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs#wished`, `apps/desktop/crates/rv-core/src/voice.rs#screen_wanted`, `apps/desktop/crates/rv-voice-protocol/src/lib.rs`, `apps/desktop/voice/src/ceiling.rs`, `apps/desktop/voice/src/call.rs#hold_down`, `apps/desktop/voice/src/video.rs`, `apps/desktop/voice/src/main.rs`, `packages/provider-api/src/calls.ts`, `packages/provider-api/src/callRecord.ts`, `packages/provider-teams/src/datachannel.ts`, `packages/provider-teams/src/calling.ts#ownStream`, `packages/provider-teams/src/running.ts#askAgainLater`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/modules/voice/index.ts`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/Ceiling.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/JitsiCall.kt#holdDown`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/MediaNews.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/NativeVideo.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceEngine.kt`, `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceModule.kt`, `apps/mobile/modules/voice/ios/Ceiling.swift`, `apps/mobile/modules/voice/ios/PeerCall.swift`, `apps/mobile/modules/voice/ios/VoiceModule.swift`

**Tests** `crates/rv-teams/src/datachannel.rs`, `crates/rv-teams/src/sdp.rs`, `apps/desktop/voice/src/ceiling.rs`, `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/crates/rv-core/tests/teams_media.rs`, `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs`, `packages/provider-teams/src/datachannel.test.ts`, `packages/provider-teams/src/running.test.ts`, `apps/mobile/modules/voice/android/src/test/java/com/rocketvibe/voice/CeilingTest.kt`, `apps/mobile/modules/voice/android/src/test/java/com/rocketvibe/voice/MediaNewsTest.kt`

**Evidence** Two desktop voice engines on one machine. Held to 920 squares, a 1280x720 share came at 640 wide or less within 0.1 s. Paused, nothing came for a second and the share went on. Freed again, it was whole after 0.1 to 0.6 s. Across a new connection a share was back after 0.3 s, and its offer carried an address.

An Android emulator sharing its screen in a call with a browser. Left still, its screen came once a second. Asked for a complete picture, the browser had one within 0.8 s. Held to 3600 squares, the 1080x2400 screen came at 635x1412, and to 920 at 318x706. Paused, nothing came for 5 s, the sound and the share going on. Freed again, a complete picture came within 0.6 s.

Not run against Teams, on a phone or on an iPhone. That the server reads the message number this way comes from other projects' captures; no call of ours has shown the fault.

**Revisit** If a live call shows a pause said another way, a bitrate counted in 1200 bit/s, or a share that Teams sends without being asked again.
