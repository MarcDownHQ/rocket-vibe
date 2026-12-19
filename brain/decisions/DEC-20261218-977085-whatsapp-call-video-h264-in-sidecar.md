# DEC-20261218-977085 WhatsApp call video is H.264 coded by the voice sidecar

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent in 1f4b956a3 and 762afbfb2.

**When** 2026-11-21

**What** A WhatsApp call's video travels as H.264 access units over a second token-guarded connection (`<token> video`) beside the PCM audio one, and rv-voice encodes and decodes it itself through the OpenH264 encoder and FFmpeg decoder libwebrtc already links, except the decoder on macOS, which is VideoToolbox because that FFmpeg carries no H.264 decoder; the sidecar resamples its 48 kHz mono to the call's 16 kHz (low-passed first) and back.

**Why** A WhatsApp call carries access units, not a peer connection, so no WebRTC track can carry it; reusing libwebrtc's codecs adds no new native dependency, and without the low-pass the 48 to 16 kHz decimation aliased this side's audio.

**Where** `apps/desktop/voice/src/pcm_video.rs#PcmVideo` `apps/desktop/voice/src/h264.rs#Encoder` `apps/desktop/voice/src/h264.rs#Decoder` `apps/desktop/voice/src/videotoolbox.rs#Decoder` `apps/desktop/voice/src/pcm_rate.rs#Decimator` `apps/desktop/voice/src/pcm_rate.rs#upsampled` `crates/rv-whatsapp/engine/src/call_video.rs`

**Tests** `apps/desktop/voice/src/pcm_video.rs` `apps/desktop/voice/src/h264.rs` `apps/desktop/voice/src/videotoolbox.rs` `apps/desktop/voice/src/pcm_rate.rs` inline tests; `.github/workflows/desktop-voice.yml` builds and tests the sidecar per platform `crates/rv-whatsapp/engine/src/call_video.rs`

**Evidence** Module docs of the four files; commits 1f4b956a3 (video, 2026-11-21), 762afbfb2 (VideoToolbox, 2026-11-24), 28822c683 and 0884c5a57 (rate module and low-pass, 2026-12-05). The audio socket itself is DEC-20261218-98b2a3.

**Revisit** If the WhatsApp engine moves into the sidecar's process, or macOS's FFmpeg build gains an H.264 decoder.
