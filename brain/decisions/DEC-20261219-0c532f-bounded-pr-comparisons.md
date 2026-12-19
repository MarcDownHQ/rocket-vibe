# DEC-20261219-0c532f Bound PR measurements for web sign-in

**Kind** Rule

**Status** active

**Who** The maintainer requested the shared template update. Codex selected the implementation and defaults.

**When** 2026-12-19

**What** Compare the single merge base with the PR head. Preserve both PR commit IDs and record the measured base separately. Stop the process group after 60 seconds per sample. The web scenario uses the Node 22 fallback because the project has no Node pin.

**Why** Changes unique to the target branch can distort the comparison. The publisher needs both original IDs to identify stale artifacts. A stalled child can outlive its timer and affect later samples.

**Where** `.repo/evidence.py#measure` `.repo/evidence.py#main` `.github/workflows/evidence.yml`

**Tests** `.repo/scenario.py` defines the workload for web sign-in. `.github/workflows/evidence.yml` runs the same driver against both snapshots on relevant PRs.

**Evidence** The [shared regression tests](https://github.com/Arzaroth/skills/blob/74120ae1d21a2dcd44ec2901bd9bf750cecfaa80/skills/new-repo/scripts/test_evidence.py) cover the cases behind this rule.

**Revisit** Reassess the sample limit when a representative run approaches one minute or the runner platform changes.
