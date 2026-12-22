# DEC-20261218-eb9133 The sidecar opens devices in 32-bit float

**Kind** Rule

**Status** active

**Who** Not recorded; fixed on branch fix/desktop-linux-voice-audio after a silent-speaker report.

**When** 2026-10-12

**What** rv-voice prefers an F32 stream config over the device's reported native format and surfaces a device that fails to open as a notice and a log line (rv-core passes the sidecar's stderr through).

**Why** cpal's PulseAudio host reported a USB sink's hardware `s24le`, which the sidecar did not convert, so speakers never opened while the 16-bit microphone did, silently; float is what WASAPI shared mode and CoreAudio already give and the sound server converts.

**Where** `apps/desktop/voice/src/audio.rs#choose` `apps/desktop/voice/src/audio.rs#WRITABLE` `apps/desktop/voice/src/audio.rs#failed`

**Tests** `apps/desktop/voice/src/audio.rs` inline tests of choose (float preferred over I24)

**Evidence** Moved from brain/decisions.md, section 'Voice'. Brain b375fc2c9 (2026-10-12).

**Revisit** If a device refuses float and needs its native format.
