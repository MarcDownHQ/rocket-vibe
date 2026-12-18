# DEC-20261218-a52b3a The Windows installer keeps Inno Setup

**Kind** Rule

**Status** active

**Who** The maintainer chose.

**When** 2026-10-10

**What** The Windows installer stays Inno Setup, dressed with 6.7's dark style, background colour and image.

**Why** A home-made installer would have to redo the uninstaller, the registry and the silent update the app runs.

**Where** `apps/desktop/data/windows/rocket-vibe.iss`; `apps/desktop/data/windows/installer-ui.iss`; `apps/desktop/data/windows/installer-preview.iss`; `apps/desktop/data/windows/installer-art.py`; `apps/desktop/scripts/package-windows.sh`; `apps/desktop/data/windows/rocket-vibe.ico`; `apps/desktop/data/windows/installer/*`.

**Tests** `.github/workflows/desktop.yml` builds the installer.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Recorded in 4d8d4e1a6.

**Revisit** If Inno Setup stops supporting the needed styling or silent updates.
