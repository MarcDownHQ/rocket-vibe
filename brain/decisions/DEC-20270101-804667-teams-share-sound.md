# DEC-20270101-804667 Mute Teams screen sound with the microphone

**Kind** Rule

**Status** active

**Who** The maintainer chose to mute both sources together. The implementing agent chose a separate opt-in after Teams accepts each share and to exclude call playback.

**When** 2027-01-01

**What** On Windows and Linux, offer computer sound only while the connected Teams call accepts the local screen. Start each share with sound off. Stop capturing sound on microphone mute or deafen. Resume with fresh samples only when both controls allow transmission and the same share still has consent. Stop sharing sound independently at any time.

**Why** A muted presenter should be able to play something privately. A new presentation should never inherit a previous decision to broadcast other apps.

**Where** `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-gpui/src/native_call.rs`, `apps/desktop/crates/rv-gtk/src/native_call.rs`, `apps/desktop/crates/rv-voice-protocol/src/lib.rs`, `apps/desktop/voice/src/audio.rs`, `apps/desktop/voice/src/call.rs`, `apps/desktop/voice/src/main.rs`, `apps/desktop/voice/src/screen_audio.rs`, `docs/protocol/rocketchat-inventory.json`.

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs` and `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs` check acceptance and a second share. `apps/desktop/crates/rv-voice-protocol/src/lib.rs` checks the command. `apps/desktop/voice/src/call.rs` and `apps/desktop/voice/src/screen_audio.rs` check mute, deafen, stop, stereo conversion, clipping and capture lifetime.

**Evidence** Synthetic microphone and computer tones at the WebRTC input. A Linux helper fixture also checked both process exclusions and separate captures after unmute and undeafen. Live Teams interoperability remains to be verified.

**Revisit** When macOS and mobile can capture other apps while excluding the call, or Teams supports separate controls for presentation audio.
