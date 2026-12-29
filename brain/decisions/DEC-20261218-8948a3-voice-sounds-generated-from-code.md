# DEC-20261218-8948a3 Call sounds are original and generated from code

**Kind** Rule

**Status** active

**Who** Not recorded who chose the ringtone by ear among four candidates; implemented in 6c36afd04.

**When** 2026-10-06

**What** Ringtone, ringback and cues are synthesised by `scripts/sounds/generate.mjs` and encoded to Ogg; the apps ship those files, no samples.

**Why** No sample means no licence to track.

**Where** `scripts/sounds/generate.mjs` `scripts/sounds/encode.sh` `assets/sounds/*.ogg` `apps/desktop/crates/rv-desktop/src/sounds.rs` `apps/web/src/sounds.ts` `apps/mobile/modules/voice/android/src/main/java/com/rocketvibe/voice/VoiceSounds.kt`

**Tests** `.github/workflows/web-client.yml` and `.github/workflows/desktop-swiftui.yml` bundle the sound files; no test checks the generator

**Evidence** Moved from brain/decisions.md, section 'Voice'. 6c36afd04 (2026-10-06). The ringtone is named 'Neon Drive' in assets/sounds/README.md.

**Revisit** If a sound needs a recorded source, which would bring a licence to track.
