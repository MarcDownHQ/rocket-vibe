# DEC-20261218-8a2e20 Spell checking uses Hunspell dictionaries, the app's language first

**Kind** Rule

**Status** active

**Who** unknown, implemented in a718ed61b.

**When** 2026-09-29

**What** The composer checks the draft against French and English Hunspell dictionaries, the app's language first, plus a personal word list: the system's dictionaries on Linux, the ones the Windows and macOS packages carry beside the app; with no dictionary nothing is marked, and dictionaries load off the main thread.

**Why** Hunspell dictionaries exist for every platform and Linux already has them installed; marking nothing without a dictionary is better than marking every word wrong.

**Where** `apps/desktop/crates/rv-desktop/src/spell.rs`

**Tests** `.github/workflows/desktop.yml`

**Evidence** Commit a718ed61b (2026-09-29, spell check in the composer). No dedicated test; the desktop workflow builds the crate.

**Revisit** If a third language is added, or GTK gains a platform spell-check API.
