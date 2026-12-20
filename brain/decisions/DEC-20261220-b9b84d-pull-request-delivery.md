# DEC-20261220-b9b84d Deliver layered branches through pull requests

**Kind** Rule

**Status** active

**Supersedes** DEC-20261218-5dadec

**Who** The maintainer requires pull requests and the reviews configured for the repository.

**When** 2026-12-20

**What** Keep branch-prefixed, layered commits. Push the topic branch and open a pull request targeting master. Verify the current head, CI, review feedback and required approvals before merging through the pull request. Verify hosted OCR if the repository is enrolled. Local review requires an explicit request.

**Why** Direct pushes bypass pull request checks and review. A passing build alone cannot establish that a review took place.

**Where** `AGENTS.md`

**Tests** `.github/workflows/baseline.yml` checks the proposed changes. The workflow does not enforce the branch policy.

**Evidence** The maintainer requested pull requests after direct delivery to master. The hosted OCR publisher does not cover this repository. The repository baseline workflow checks changes independently of review.

**Revisit** If review hosting or branch protection changes.
