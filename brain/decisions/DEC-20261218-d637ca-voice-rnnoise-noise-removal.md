# DEC-20261218-d637ca RNNoise (nnnoiseless) removes noise on desktop and Android

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in 855e6223e (desktop) and 2d7c7c64c (Android).

**When** 2026-10-07

**What** Noise removal uses the Rust `nnnoiseless` port of RNNoise on both apps: after the echo canceller in the sidecar, and on Android on the captured buffer through three JNI functions in `crates/rv-voice-mobile`, built like the crypto library.

**Why** nnnoiseless is Rust, BSD, with its model built in; WebRTC's own suppression is gentler and Krisp needs LiveKit Cloud; three JNI functions do not justify a bindings generator.

**Where** `apps/desktop/voice/src/audio.rs#DenoiseState` `crates/rv-voice-mobile/src/lib.rs#Java_com_rocketvibe_voice_Denoiser_process` `crates/rv-voice-mobile/Cargo.toml` `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/Denoiser.kt#Denoiser` `apps/mobile/modules/voice/build-android.mjs`

**Tests** `apps/desktop/voice/src/audio.rs` inline tests; `.github/workflows/mobile.yml` builds the JNI library; no dedicated Android denoiser test exists

**Evidence** Moved from brain/decisions.md, section 'Voice'. Brain 7c916f84b (2026-10-07).

**Revisit** If a better open model appears or self-hosted Krisp-like suppression becomes available.
