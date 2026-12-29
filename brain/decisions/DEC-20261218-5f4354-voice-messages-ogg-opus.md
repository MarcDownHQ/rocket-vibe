# DEC-20261218-5f4354 Desktop voice messages are recorded as Ogg/Opus

**Kind** Rule

**Status** active

**Who** unknown, implemented in 4b8efb7b0.

**When** 2026-09-24

**What** The GTK recorder writes the microphone to Ogg/Opus at 32 kbit/s through GStreamer into the user cache, closes the file by end-of-stream within 3 s, treats a zero-byte file as empty and deletes it on cancel; `RV_AUDIO_SOURCE` can name another source for tests.

**Why** Ogg/Opus is what Rocket.Chat's web and mobile clients both play, so a desktop voice message reaches every recipient; an unclosed Ogg file would not play.

**Where** `apps/desktop/crates/rv-desktop/src/recorder.rs`

**Tests** `apps/desktop/scripts/smoke.sh`

**Evidence** Commit 4b8efb7b0 (2026-09-24, voice messages). brain/features/voice-messages.md, Desktop "Recording" and "Finishing". No dedicated test; the smoke script drives the recorder with a test tone through `RV_AUDIO_SOURCE`.

**Revisit** If a target client stops playing Ogg/Opus, or the SwiftUI app records in another format.
