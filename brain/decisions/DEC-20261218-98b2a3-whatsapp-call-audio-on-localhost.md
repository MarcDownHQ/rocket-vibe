# DEC-20261218-98b2a3 WhatsApp call audio is served on localhost

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (2026-11-11). libopus was added on 2026-12-06.

**When** 2026-11-11

**What** The WhatsApp engine serves a call's 16 kHz PCM audio on its own TCP socket on 127.0.0.1, guarded by a token, and the desktop voice sidecar and the Android Kotlin code connect to it the same way; libopus is built from the bundled source with CMake on every target, Android's NDK included.

**Why** The audio devices, echo canceller and mix live in the sidecar on desktop and in Kotlin on Android, outside the process that runs the engine; one socket serves both hosts instead of a PCM channel per host. Without libopus a peer's standard Opus (MLow's CELT escape or a switch to Opus) went unheard and a switch to Opus silenced the call both ways.

**Where** `crates/rv-whatsapp/engine/src/calls.rs#bridge` `crates/rv-whatsapp/engine/src/wire.rs` `apps/desktop/voice/src/call.rs`

**Tests** `crates/rv-whatsapp/engine/src/calls.rs` `crates/rv-whatsapp/tests/voip_call_events.rs` `packages/provider-whatsapp/src/calls.test.ts`

**Evidence** Moved from brain/decisions.md, section 'WhatsApp calls: the engine serves its audio on localhost (2026-11-11)'. libopus build added 2026-12-06 per the same entry.

**Revisit** If the engine moves into the same process as the audio chain on both platforms.
