# DEC-20261229-e4d65a Teams bundled audio

**Kind** Rule

**Status** active

**Who** The maintainer requires native Teams calling and validation of camera and screen sharing. The implementing agent chose the source mapping and two-peer regression test.

**When** 2026-12-29

**What** On incoming Teams offers and answers, translate a single nonzero audio SSRC range into a standard WebRTC source when the remote side sends audio and supplies no explicit source. Preserve existing sources and video extensions. Linux voice CI must verify decoded audio, camera and screen sharing at both ends when the sidecar, desktop call handling or Teams SDP translator changes.

**Why** A bundled video track could leave WebRTC without incoming audio. The service supplied the exact audio source in its range. Keeping video routing intact allows camera and screen tracks to retain their negotiated identifiers.

**Where** `crates/rv-teams/src/sdp.rs#audio_source`, `packages/provider-teams/src/calling.ts#audioSource`, `.github/workflows/desktop-voice.yml`

**Tests** `crates/rv-teams/src/sdp.rs#bundled_audio_has_a_source_on_both_sides_of_the_call`, `packages/provider-teams/src/calling.test.ts`, `apps/desktop/crates/rv-core/tests/teams_media.rs#teams_audio_camera_and_screen_in_both_directions`

**Evidence** Microsoft Test Call on Linux with synthetic microphone input. Without the source, only outbound packet counts advanced. With the advertised source, inbound packet counts advanced and decoded speech registered while video stayed negotiated. The two-peer test failed on the parent implementation even though both peers connected, then passed with the mapping. See [native calls](../architecture/native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06).

**Revisit** If Teams advertises multiple simultaneous audio sources, or changes the advertised source without renegotiating.
