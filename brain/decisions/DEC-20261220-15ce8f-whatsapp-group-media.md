# DEC-20261220-15ce8f Carry WhatsApp group calls over the native media bridge

**Kind** Rule

**Status** active

**Who** The maintainer requested WhatsApp group video calls. The implementing agent chose the invitation and media handling.

**When** 2026-12-20

**What** Keep the existing mixed audio socket. For group video, send a member ID with each picture and a separate stop message per member. Render each remote camera with its own decoder. A full offer can be answered with local video off.

**Why** A notification alone has no offer to accept. One participant leaving or stopping a camera must leave the other streams intact.

**Where** `apps/desktop/voice/src/call.rs` `apps/desktop/voice/src/pcm_video.rs` `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/JitsiCall.kt` `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/PcmVideo.kt` `apps/mobile/modules/voice/ios/PCMVideo.swift` `apps/mobile/modules/voice/ios/VoiceEngine.swift` `crates/rv-whatsapp/engine/src/actions.rs` `crates/rv-whatsapp/engine/src/call_video.rs` `crates/rv-whatsapp/engine/src/calls.rs` `crates/rv-whatsapp/engine/src/engine.rs` `crates/rv-whatsapp/engine/src/lib.rs` `crates/rv-whatsapp/engine/src/receive.rs` `crates/rv-whatsapp/engine/src/wire.rs` `crates/rv-whatsapp/engine/src/group_calls.rs`

**Tests** `apps/desktop/voice/src/pcm_video.rs` `apps/mobile/modules/voice/android/src/test/java/com/rocketvibe/voice/PcmVideoWireTest.kt` `crates/rv-whatsapp/engine/src/call_video.rs` `crates/rv-whatsapp/engine/src/group_calls.rs`

**Evidence** The vendored library supplies a connected roster, identifies video by user, device and relay ID, and mixes group audio into the existing 60 ms frames.

**Revisit** When the provider carries multiple simultaneous pictures per user or native decoders need a smaller subscription limit.
