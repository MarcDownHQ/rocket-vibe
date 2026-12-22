# DEC-20261219-1b5d51 Project skills are only brain and release

**Kind** Rule

**Status** active

**Who** The maintainer asked to adopt the shared repository baseline and to retire feature-treatment in favour of the global babysit-pr skill (2026-12-19); the implementing agent chose the symlink layout the baseline prescribes.

**When** 2026-12-19

**What** The repository keeps only the project-specific skills, `.claude/skills/brain` (managed by the baseline) and `.claude/skills/release`, exposed to every agent through relative symlinks in `.agents/skills/`. Shared workflow skills such as babysit-pr are used from the maintainer's global install and never copied in; the per-repository feature-treatment skill is retired and its merge recipe lives in AGENTS.md.

**Why** A vendored copy of a shared skill drifts from the global one, and a second delivery workflow next to babysit-pr let agents follow different review and merge rules per repository; one global copy keeps every repository on the same procedure.

**Where** `.agents/skills/*` `.claude/skills/release/SKILL.md`

**Tests** `.github/workflows/baseline.yml` runs the managed-file and decision checks that keep the brain skill identical to the template; no test covers the symlinks themselves.

**Evidence** Baseline rule in the new-repo template ("Retire the duplicate feature-treatment skill", "Link brain and release into .agents/skills/"); feature-treatment removed on branch chore/repo-baseline.

**Revisit** When a tool reading `.agents/skills/` cannot follow symlinks, or a second project-specific skill appears.
