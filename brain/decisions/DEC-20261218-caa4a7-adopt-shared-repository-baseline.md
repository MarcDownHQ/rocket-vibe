# DEC-20261218-caa4a7 Adopt the shared repository baseline

**Kind** Rule

**Status** active

**Who** The maintainer asked for the shared `new-repo` baseline to be rolled out to all of their repositories, this one included; the managed files are the template's, copied unchanged.

**When** 2026-12-19

**What** The repository carries the maintainer's shared baseline: the managed files listed with their hashes in `.repo/baseline.json` (decision register check, brain link check, branch stack check, security scan and Semgrep rules, PR evidence comparison, the `mise` tasks) are copied from the template and never edited here, and `mise run check` / `mise run gate` plus the `baseline` and `evidence` workflows enforce them.

**Why** Repository conventions held only as prose in agent instructions drifted and were skipped; enforced checks make them fail loudly instead, and one template shared by every repository keeps a single source of truth for those conventions, so a fix lands in the template and reaches each repository the same way.

**Where** `.repo/baseline.json` `.repo/decisions.py` `.repo/brain.py` `.repo/stack.py` `.repo/evidence.py` `.repo/security.py` `.repo/scan` `.repo/semgrep.yml` `mise-tasks/check` `mise-tasks/gate` `mise-tasks/audit` `mise-tasks/decision` `mise-tasks/why` `.github/workflows/evidence.yml`

**Tests** `.github/workflows/baseline.yml` runs the stack, decision, brain and security checks on every push; `.github/workflows/evidence.yml` compares PR evidence

**Evidence** Adopted in e77a5962b on branch `chore/repo-baseline`, the day the template was rolled out to the maintainer's other repositories; it replaced the prose register `brain/decisions.md` with `brain/decisions/`.

**Revisit** When the template publishes a new baseline version, or if a managed file needs a project-specific change (then it leaves `.repo/baseline.json` and gets its own record).
