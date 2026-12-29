# DEC-20261229-e4d65a Teams bundled audio

**Kind** Rule

**Status** active

**Who** The maintainer requires native Teams calling. The implementing agent chose the source mapping.

**When** 2026-12-29

**What** On incoming Teams offers and answers, translate a single nonzero audio SSRC range into a standard WebRTC source when the remote side sends audio and supplies no explicit source. Preserve existing sources and video extensions.

**Why** A bundled video track could leave WebRTC without incoming audio. The service supplied the exact audio source in its range. Keeping video routing intact allows camera and screen tracks to retain their negotiated identifiers.

**Where** `crates/rv-teams/src/sdp.rs#audio_source`, `packages/provider-teams/src/calling.ts#audioSource`

**Tests** `crates/rv-teams/src/sdp.rs#bundled_audio_has_a_source_on_both_sides_of_the_call`, `packages/provider-teams/src/calling.test.ts`

**Evidence** Microsoft Test Call on Linux with synthetic microphone input. Without the source, only outbound packet counts advanced. With the advertised source, inbound packet counts advanced and decoded speech registered while video stayed negotiated. See [native calls](../architecture/native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06).

**Revisit** If Teams advertises multiple simultaneous audio sources, or changes the advertised source without renegotiating.
