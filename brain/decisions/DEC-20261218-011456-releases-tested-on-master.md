# DEC-20261218-011456 Releases are tested on master without a release branch

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-12-10

**What** A release pushes its docs sweep and version bump straight to master, dispatches the full CI tier there and tags the exact commit those runs saw green; no `release/<x.y.z>` branch is used.

**Why** Everything else already lands on master directly, so the branch only added a merge, a deletion and caches nothing read again; tagging the tested commit guarantees the desktop tag run finds those runs' packages to publish.

**Where** `.claude/skills/release/SKILL.md` `.github/workflows/desktop.yml` `.github/workflows/nightly.yml`

**Tests** `.github/workflows/desktop.yml`

**Evidence** Moved from brain/decisions.md, section 'Releases are tested on master, without a release branch (2026-12-10)'. Commit 7765b0e01. No dedicated test; the desktop workflow's tag run is what fails without green master runs.

**Revisit** If master needs to stay releasable while a failed full tier is being fixed, since master carries the new version number until the fix lands.
