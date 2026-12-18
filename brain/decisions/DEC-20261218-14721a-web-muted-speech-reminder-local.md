# DEC-20261218-14721a Speaking while muted is detected locally and reminded once

**Kind** Rule

**Status** active

**Who** unknown, implemented in bf4082248 ('warn when speaking while muted').

**When** 2026-10-11

**What** While the microphone is muted, an unpublished local capture (never connected to a speaker or an RTP sender) detects speech; after 600 ms of continuous speech the call shows one reminder, at most once every 10 s, reset when the user unmutes or stops speaking; the browser mirrors the desktop's `MutedSpeechReminder`.

**Why** A muted participant who starts talking should learn it, and the detection must not send or play any of that audio.

**Where** `apps/web/src/muted-speech.ts#MutedSpeechReminder` `apps/web/src/muted-speech.ts#MutedMicrophoneMonitor` `apps/desktop/crates/rv-voice-protocol/src/lib.rs#MutedSpeechReminder`

**Tests** `apps/web/tests/muted-speech.test.ts`

**Evidence** bf4082248 (2026-10-11).

**Revisit** If the reminder moves to the server or the thresholds change on the desktop.
