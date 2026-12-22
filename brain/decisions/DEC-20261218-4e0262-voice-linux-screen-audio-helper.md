# DEC-20261218-4e0262 Linux screen sound runs in the rv-screen-audio helper

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in 6027b9d41.

**When** 2026-10-07

**What** On Linux a separate binary, `rv-screen-audio`, captures the screen's sound through PipeWire by linking every other app's output stream to its capture node (skipping excluded pids) and hands rv-voice raw PCM on a pipe.

**Why** libwebrtc defines weak stubs of PipeWire's C functions, so PipeWire bindings linked into rv-voice called empty stubs and crashed; a sink's monitor would also carry the call, which per-stream linking (as venmic does for Discord) avoids.

**Where** `apps/desktop/voice/screen-audio/src/main.rs#excluded` `apps/desktop/voice/screen-audio/Cargo.toml` `apps/desktop/voice/scripts/build-screen-audio-linux.sh` `apps/desktop/voice/src/screen_audio.rs`

**Tests** `.github/workflows/desktop-voice.yml` builds the helper; no dedicated test of the PipeWire graph exists

**Evidence** Moved from brain/decisions.md, section 'Voice'. 6027b9d41 (2026-10-07), brain 24cf5de26.

**Revisit** If libwebrtc stops shadowing PipeWire symbols, or Linux gains a portal API for per-app audio capture.
