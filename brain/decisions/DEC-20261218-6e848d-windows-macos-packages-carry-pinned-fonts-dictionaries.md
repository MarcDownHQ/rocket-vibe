# DEC-20261218-6e848d Windows and macOS packages carry pinned emoji font and spelling dictionaries

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent in a718ed61b and b09fbd02d.

**When** 2026-09-29

**What** The Windows, macOS and AppImage builds bundle Noto Color Emoji and Hunspell dictionaries (English from SCOWL, French from Grammalecte) fetched at fixed commits with their licence notices, while distribution packages use the system's.

**Why** Through fontconfig and cairo the systems' own emoji fonts draw raised above the text on macOS and without flags on Windows, and those systems ship no Hunspell dictionaries for the GTK spell check; pinning the commits keeps builds reproducible and the notices exact.

**Where** `apps/desktop/scripts/fetch-emoji-font.sh` `apps/desktop/scripts/fetch-dictionaries.sh`

**Tests** `.github/workflows/desktop.yml` runs both from the package scripts on every packaging build; no dedicated test exists

**Evidence** Script headers; commits a718ed61b (dictionaries) and b09fbd02d (emoji font), 2026-09-29, called from `apps/desktop/scripts/package-windows.sh`, `apps/desktop/scripts/package-macos.sh` and `apps/desktop/scripts/appimage-build.sh`.

**Revisit** If the GTK spell check or emoji rendering moves to platform APIs, or upstream moves the pinned files.
