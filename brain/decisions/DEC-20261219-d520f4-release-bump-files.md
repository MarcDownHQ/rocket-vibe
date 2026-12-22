# DEC-20261219-d520f4 Release bump files

**Kind** Rule

**Status** active

**Who** The maintainer, while rolling out decision coverage.

**When** 2026-12-19

**What** Each app's release bump edits the version only in these files. Mobile: app.json (version and versionCode), package.json and package-lock.json. Desktop: the workspace manifest and lockfile, plus the voice workspace's two manifests and its lockfile. Vibez: the server manifest and the root lockfile. The changelogs are narrative and need no record. Each app keeps its own version, as DEC-20261218-c64274 says. The release commit ends with a Decision line naming this record. A file that starts carrying the version joins this record and the release skill in the same branch.

**Why** A version bump changes no rule in the files it edits, yet the decision check asks every changed file for a record or a reason. Listing the bumped files once lets the release commit explain all of them with a single Decision line naming this record, and keeps the release skill and the check reading the same list.

**Where** `apps/mobile/app.json` `apps/mobile/package.json` `apps/mobile/package-lock.json` `apps/desktop/Cargo.toml` `apps/desktop/Cargo.lock` `apps/desktop/voice/Cargo.toml` `apps/desktop/voice/screen-audio/Cargo.toml` `apps/desktop/voice/Cargo.lock` `apps/server/Cargo.toml` `Cargo.lock` `.claude/skills/release/SKILL.md`

**Tests** `scripts/version.mjs` refuses a tag whose app version disagrees, and `.github/workflows/mobile.yml` `.github/workflows/desktop.yml` `.github/workflows/server-release.yml` run it on every tag. `.repo/decisions.py` refuses a release commit that edits a file missing here.

**Evidence** The release skill's bump section lists these files. A simulated bump of all three apps on 2026-12-19 failed the decision check on each of them without a Decision line.

**Revisit** If an app's version comes to live in a single file the others derive from at build time.
