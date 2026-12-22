# DEC-20261218-789c96 End-to-end runs assert both the screen and the server

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent in 500d98bb5 (mobile) and c6d4e63c3, fc5bff0a0 and e1f780fe2 (desktop).

**When** 2026-07-10

**What** The end-to-end tests drive the real app against the local Rocket.Chat bench (mobile: Maestro flows for login, send, reconnect, upload and 2FA on a dev build in the emulator; desktop: the app headless in the build image against the bench seeded by `scripts/seed.mjs`, with a second user acting over REST at the same time) and pass only when the app shows each message exactly once and a harness finds each effect (send, delete, reaction, quote, edit, thread reply, upload) exactly once on the server; the mobile 2FA harness is the only code allowed to call DDP methods, desktop line coverage can include an instrumented end-to-end run, and both suites need the local bench and are run by hand, not in CI.

**Why** A test that only reads the app's own state can pass on the optimistic render or a caption left in the composer while the server holds a duplicate or nothing; checking both sides catches double sends and lost deletions, and an assertion with no side effect is an empty test. The 2FA methods have no REST equivalent and the client itself never calls DDP methods.

**Where** `apps/desktop/scripts/e2e.sh` `apps/desktop/scripts/e2e-actions.sh` `apps/desktop/scripts/coverage.sh` `apps/mobile/e2e/run.sh` `apps/mobile/e2e/harness/check-server.mjs` `apps/mobile/e2e/harness/post-as-bob.mjs` `apps/mobile/e2e/harness/totp.mjs` `apps/mobile/e2e/harness/two-factor.mjs`

**Tests** `apps/desktop/scripts/e2e.sh` `apps/desktop/scripts/e2e-actions.sh` `apps/mobile/e2e/flows/01-login.yaml` `apps/mobile/e2e/flows/02-send.yaml` `apps/mobile/e2e/flows/04-upload.yaml` `apps/mobile/e2e/flows/05-two-factor.yaml` are the tests themselves; `.github/workflows/desktop.yml` runs the unit and integration suites that `apps/desktop/scripts/coverage.sh` measures

**Evidence** Commits 500d98bb5 (mobile Maestro suite, 2026-07-10, step 8.8), c6d4e63c3 (desktop e2e, 2026-09-23), e1f780fe2 (coverage, 2026-09-23), fc5bff0a0 (message actions, 2026-09-24); brain/architecture/testing.md; the empty-test principle is DEC-20261218-ce450d. No CI job runs the end-to-end scripts.

**Revisit** If CI gains a seeded Rocket.Chat bench or an emulator, run the suites there.
