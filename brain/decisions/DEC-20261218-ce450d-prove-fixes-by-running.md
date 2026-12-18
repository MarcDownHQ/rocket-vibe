# DEC-20261218-ce450d Prove changes by running them

**Kind** Rule

**Status** active

**Who** The maintainer (standing instructions).

**When** 2026-10-04

**What** A change is checked by running it (type check and a real launch), a fix is proven by removal (its test fails without it), and an assertion that passes with no side-effect output counts as an empty test.

**Why** Rereading code never run is rereading an intention: running caught a broken env.sh thought tested and a compose file that created a passwordless admin on a LAN-exposed server.

**Where** `AGENTS.md` `brain/architecture/testing.md`

**Tests** `.github/workflows/mobile.yml` `.github/workflows/desktop.yml` `.github/workflows/web-client.yml` run each app's gate

**Evidence** Moved from brain/decisions.md, section 'Repository and process'. Entry written in c0c368484 (2026-10-04); the incidents are recorded in AGENTS.md.

**Revisit** Never as a principle; revisit the per-change ceremony if regressions slip through.
