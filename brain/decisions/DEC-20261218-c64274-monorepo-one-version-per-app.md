# DEC-20261218-c64274 One monorepo, one version per app

**Kind** Rule

**Status** active

**Who** Not recorded; implemented on branch monorepo in b40d3cc01, release notes rule in 46cf7dd78.

**When** 2026-09-24

**What** Each app has one version in the file that owns it (mobile `app.json` with matching `package.json` and versionCode = major*10000 + minor*100 + patch, desktop and server `Cargo.toml`), checked by `scripts/version.mjs`; CI checks an app only when its files change and builds packages only on an `<app>-vX.Y.Z` tag or a manual run, with that version's changelog section as mandatory release notes.

**Why** Independent apps release independently from one repository; the versionCode formula makes every Android release install over the previous one; a release without notes is refused.

**Where** `scripts/version.mjs#mobile` `scripts/changelog.mjs` `.github/workflows/mobile.yml` `.github/workflows/desktop.yml` `.github/workflows/server-release.yml` `apps/desktop/Cargo.toml`

**Tests** `.github/workflows/desktop.yml` and `.github/workflows/mobile.yml` run version.mjs and changelog.mjs on every tag

**Evidence** Moved from brain/decisions.md, section 'Repository and process'. b40d3cc01 (2026-09-24), 46cf7dd78 (2026-09-27).

**Revisit** If two apps must ship in lockstep (shared protocol break) and separate versions start to mislead.
