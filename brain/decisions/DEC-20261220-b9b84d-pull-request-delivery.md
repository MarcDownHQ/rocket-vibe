# DEC-20261220-b9b84d Deliver layered branches through pull requests

**Kind** Rule

**Status** active

**Supersedes** DEC-20261218-5dadec

**Who** The maintainer requires pull requests and hosted OCR.

**When** 2026-12-20

**What** Keep branch-prefixed, layered commits. Push the topic branch and open a pull request targeting master. Check hosted OCR on its current head along with the required checks and approvals before merging through the pull request.

**Why** Direct merges skipped hosted review. Successful build and test jobs alone do not establish that the review took place.

**Where** `AGENTS.md`

**Tests** `.github/workflows/baseline.yml` checks the proposed changes. The workflow does not enforce the branch policy.

**Evidence** The maintainer changed the delivery rule after a direct merge missed hosted review.

**Revisit** If review hosting or branch protection changes.
