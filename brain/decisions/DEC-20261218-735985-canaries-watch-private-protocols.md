# DEC-20261218-735985 Daily canaries watch the private protocols

**Kind** Rule

**Status** active

**Who** The maintainer decided on daily canaries (2026-10-23).

**When** 2026-10-23

**What** A daily GitHub Actions workflow checks that the WhatsApp, Slack and Teams shapes the apps rely on have not moved and opens an issue only when a check breaks; without a dedicated Teams tenant or spare WhatsApp number, canaries read public material only (whatspec's extraction of the WhatsApp Web bundle, the Teams and Slack web bundles), each reading what it expects from the code, and a newer upstream is reported, not alarmed on.

**Why** These private surfaces can change without notice; reading expectations from the code keeps a refactor from leaving checks on stale values, and alarming only on breakage avoids noise from harmless upstream bumps.

**Where** `.github/workflows/canaries.yml` `scripts/canaries/run.mjs` `scripts/canaries/lib.mjs` `scripts/canaries/issues.mjs` `scripts/canaries/whatsapp.mjs` `scripts/canaries/teams.mjs` `scripts/canaries/slack.mjs`

**Tests** `scripts/canaries/canaries.test.mjs`

**Evidence** Moved from brain/decisions.md, section 'Canaries watch the private protocols (2026-10-23)'. Commit 54aa14b31.

**Revisit** When a Slack test workspace or a Teams work tenant exists, add authenticated canaries.
