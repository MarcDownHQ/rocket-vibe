# DEC-20261218-f92f42 Android builds are local, never EAS

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-07-09

**What** Android builds run `expo prebuild` then Gradle, locally and on CI, never through EAS.

**Why** Builds stay reproducible on the maintainer's machine and CI without a third-party build service or account.

**Where** `apps/mobile/scripts/env.sh` sets the local JDK and SDK; `.github/workflows/mobile.yml` runs prebuild and Gradle.

**Tests** `.github/workflows/mobile.yml`.

**Evidence** Moved from brain/decisions.md, section 'Mobile platform constraints'. Roadmap 687585f4c and local build chain 0265f2bf1 (2026-07-09).

**Revisit** Never planned; only if local Android builds become impossible.
