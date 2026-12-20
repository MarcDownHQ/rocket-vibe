# DEC-20261218-5dadec Layered branches merged into master

**Kind** Rule

**Status** superseded

**Who** The maintainer (standing instructions).

**When** 2026-10-04

**What** Work happens on branches whose commits carry the branch name in brackets and are layered (mechanical, then behaviour, then tests and docs), merged into master with a `merge <branch>: <summary>` commit; master takes no PRs.

**Why** Each layer can be reviewed, reverted or bisected alone, and the merge commit names the whole change.

**Where** `AGENTS.md`

**Tests** `.github/workflows/baseline.yml` checks each changed file is explained by a decision or commit trailer; no check enforces the layering itself

**Evidence** Moved from brain/decisions.md, section 'Repository and process'. Entry written in c0c368484 (2026-10-04); `git log --merges` shows the merge commits.

**Revisit** If the repo moves to pull requests or squash merges.
