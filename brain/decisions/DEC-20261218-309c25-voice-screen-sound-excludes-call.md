# DEC-20261218-309c25 A shared screen's sound leaves out the call by default

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in 362f9cc20 (Windows) and 6027b9d41 (Linux).

**When** 2026-10-07

**What** A shared screen's sound excludes the call itself unless the sharer opts in (for recording or streaming the whole call); Windows excludes the sidecar process from loopback, Linux skips it in rv-screen-audio, the web checks the browser excluded its own audio, Android mixes what it may capture into the microphone track.

**Why** Sending the call back to the room makes everyone hear themselves.

**Where** `apps/desktop/crates/rv-core/src/voice.rs#share_call` `apps/desktop/voice/src/screen_audio.rs#start` `apps/web/src/voice-share-audio.ts#excludesOwnAudio` `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceEngine.kt#screenAudio`

**Tests** `apps/desktop/crates/rv-core/tests/voice.rs` (share_sources_and_listening_choices_reach_the_sidecar); `apps/web/tests/voice.mjs`

**Evidence** Moved from brain/decisions.md, section 'Voice'. Brain 44d928fb7 (2026-10-07). Android cannot capture call audio at all.

**Revisit** If a platform cannot exclude the call and users report echo, or the opt-in is never used.
