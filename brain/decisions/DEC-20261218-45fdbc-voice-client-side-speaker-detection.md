# DEC-20261218-45fdbc Clients detect who speaks from the audio

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in 855e6223e and 2d7c7c64c.

**When** 2026-10-07

**What** Each client derives speaking indicators from audio levels of the tracks it holds (RNNoise's voice probability for its own microphone) with a 350 ms hangover, not from LiveKit's active speakers.

**Why** LiveKit's active speakers come from the SFU with a fixed threshold and miss a whisper; each client already holds every track.

**Where** `apps/desktop/voice/src/audio.rs#Activity` `apps/web/src/voice-activity.ts#VoiceActivity` `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceEngine.kt#remoteHeard`

**Tests** `apps/web/tests/voice-activity.test.ts`; `apps/desktop/voice/src/audio.rs` inline tests

**Evidence** Moved from brain/decisions.md, section 'Voice'. Brain 7c916f84b (2026-10-07).

**Revisit** If client-side level metering costs too much battery on mobile.
