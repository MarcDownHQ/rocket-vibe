# DEC-20261218-f319de Voice choices are kept per machine, one file per choice

**Kind** Rule

**Status** active

**Who** unknown, implemented in 4862990d1.

**When** 2026-10-07

**What** The microphone, the speakers, whether a shared screen's sound joins the call, the listening choices (each person's volume and mute, the noise remover) and a share's last quality are kept by rv-core in the config directory the desktop apps share, one file per choice, not per account.

**Why** Audio devices belong to the machine, not to a server account; one file per choice lets an older app read the choices it knows and ignore the rest, and GTK and SwiftUI see the same settings.

**Where** `apps/desktop/crates/rv-core/src/voice_prefs.rs#VoicePrefs`

**Tests** `apps/desktop/crates/rv-core/src/voice_prefs.rs` inline unit tests, run by `.github/workflows/desktop.yml`

**Evidence** 4862990d1 (voice choices kept by rv-core, 2026-10-07). Who asked is not recorded.

**Revisit** When a choice needs to differ per account (a per-server microphone), add an account key to that file only.
