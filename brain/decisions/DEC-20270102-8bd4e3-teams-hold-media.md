# DEC-20270102-8bd4e3 Teams hold media

**Kind** Rule

**Status** active

**Who** Implementer choice for the desktop call engine.

**When** 2027-01-02

**What** Treat local hold as a media state of an externally signalled call. Stop the share and its sound, release the camera, use an unbuffered audio track with no input, pause video senders, discard incoming playback and hide remote video. Keep the negotiated directions and apply the same state to replacement connections. Resume opens a fresh camera if needed and respects the latest microphone and deafen settings. Sharing requires a new request.

**Why** Closing a capture alone still lets WebRTC send frames. Replacing a peer connection creates new senders. A request identifier lets the controller distinguish a confirmed transition from a stale reply. End the sidecar if it cannot confirm the transition within a second so an incompatible engine cannot silently leave the call live.

**Where** `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-voice-protocol/src/lib.rs`, `apps/desktop/voice/src/main.rs`, `apps/desktop/voice/src/audio.rs`, `apps/desktop/voice/src/video.rs`, `apps/desktop/voice/src/call.rs`.

**Tests** `apps/desktop/crates/rv-core/tests/voice.rs`, `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs`, `apps/desktop/crates/rv-core/tests/teams_media.rs`, `apps/desktop/crates/rv-voice-protocol/src/lib.rs`, `apps/desktop/voice/src/audio.rs`, `apps/desktop/voice/src/call.rs`.

**Evidence** Two local WebRTC engines with synthetic inputs continued to deliver frames after closing capture and again when only the original sender was paused. Pausing the replacement video senders kept the camera quiet. Pausing an audio encoding could strand it on a second resume. Replacing the microphone with an unbuffered track kept audio quiet and allowed repeated resumes without another offer.

**Revisit** When integrating Teams hold and resume signalling, keep the media paused through refused requests and until resume is confirmed. Verify on live calls.
