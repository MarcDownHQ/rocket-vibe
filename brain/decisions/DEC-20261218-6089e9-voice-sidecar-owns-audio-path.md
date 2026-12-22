# DEC-20261218-6089e9 The desktop sidecar owns its audio devices through cpal

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in 855e6223e.

**When** 2026-10-07

**What** rv-voice plays and captures sound itself through cpal (WASAPI, CoreAudio, PulseAudio's protocol in pure Rust on Linux) and hands WebRTC's audio processing module its own mix as the echo canceller's reference.

**Why** libwebrtc's device module feeds the microphone to WebRTC and plays the room with no hook: no per-person volume, local mute, input volume, meter or third-party noise remover; cpal's PipeWire host would link libpipewire, which libwebrtc's stubs shadow.

**Where** `apps/desktop/voice/src/audio.rs#Audio` `apps/desktop/voice/src/audio.rs#Mix` `apps/desktop/voice/Cargo.toml` `apps/desktop/crates/rv-gtk/src/settings/voice.rs`

**Tests** `apps/desktop/voice/src/audio.rs` inline tests; `.github/workflows/desktop-voice.yml`

**Evidence** Moved from brain/decisions.md, section 'Voice'. 855e6223e (2026-10-07), brain 7c916f84b.

**Revisit** If libwebrtc's device module gains hooks for per-track gain and processing.
