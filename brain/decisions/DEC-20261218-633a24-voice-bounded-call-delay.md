# DEC-20261218-633a24 The sidecar bounds the call's audio delay

**Kind** Rule

**Status** active

**Who** Not recorded; implemented after a multi-second delay seen on 2026-10-13.

**When** 2026-10-13

**What** On Linux rv-voice asks for fixed 10/20 ms periods, and microphone frames waiting past 50 ms are dropped before LiveKit's paced source.

**Why** cpal's default buffer size let PulseAudio and PipeWire pick 2 s, delaying a call by seconds; LiveKit's paced source fills a gap with silence and never catches up, so a dropped frame is a glitch once instead of a delay for the rest of the call.

**Where** `apps/desktop/voice/src/audio.rs#period` `apps/desktop/voice/src/audio.rs#SEND_BACKLOG` `apps/desktop/voice/src/audio.rs#shed`

**Tests** `apps/desktop/voice/src/audio.rs` inline tests (backlog shed to 50 ms)

**Evidence** Moved from brain/decisions.md, section 'Voice'. Brain 791384630 (2026-10-13).

**Revisit** If drops become audible on slow machines, or LiveKit's source catches up by itself.
