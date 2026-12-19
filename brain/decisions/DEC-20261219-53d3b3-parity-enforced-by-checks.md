# DEC-20261219-53d3b3 Parity is enforced by checks, not only by instructions

**Kind** Rule

**Status** active

**Who** The maintainer asked that the parity docs be kept and enforced (2026-12-19); the implementing agent chose the two mechanisms and the interface paths mapped.

**When** 2026-12-19

**What** `brain/parity.md` stays the count of what each app (Android, GTK, SwiftUI, web) does, and two checks hold it: `.repo/parity.py`, run by `.repo/lint`, rejects a table row whose app cells are not `done`, `partial`, `missing`, `mapped` or `n/a`, or an owed cell (`partial`, `missing`, `mapped`) with an empty note; `brain/impact.json` maps every app's interface code (mobile `app/` and `ui/`, `rv-gtk`, the SwiftUI sources, web `src/`) to `brain/parity.md`, so the brain check of the gate fails a branch that changes it without updating the page or giving `Brain-unchanged: brain/parity.md | reason` in a commit body.

**Why** Parity was a written rule in the agent instructions only, and a rule an agent can skip silently drifts; making the page well-formed and making every interface change answer for it keeps the four apps' debt visible.

**Where** `.repo/parity.py#check` `.repo/lint` `brain/impact.json`

**Tests** `.repo/lint` runs the parity check on every check and gate run; `.github/workflows/baseline.yml` runs the brain check of each pull request range.

**Evidence** Request of 2026-12-19 while adopting the shared baseline; the first run found two malformed rows (unescaped pipes in a code span, an extra column), fixed in the same commit.

**Revisit** When the interface code moves (a new app or source root), or when the Brain-unchanged trailers outnumber real parity updates.
