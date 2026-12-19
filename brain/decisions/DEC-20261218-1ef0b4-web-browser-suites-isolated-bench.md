# DEC-20261218-1ef0b4 Web browser suites run only against a disposable loopback bench

**Kind** Rule

**Status** active

**Who** unknown, implemented in 6eda44807 by the implementing agent.

**When** 2026-10-08

**What** The Playwright suites refuse any `RV_WEB_TEST_URL` that is not 127.0.0.1 or localhost; `configure-bench.mjs` writes disposable credentials and settings for that local server only, `smtp.mjs` is a loopback SMTP sink that records the server's mails for the e-mail tests, and `storage.ts` gives the unit tests an in-memory IndexedDB.

**Why** The suites create accounts, send mail and delete data: pointed at a real server they would damage it.

**Where** `apps/web/tests/configure-bench.mjs` `apps/web/tests/smtp.mjs` `apps/web/tests/storage.ts`

**Tests** `apps/web/tests/browser.mjs` `.github/workflows/web-client.yml`

**Evidence** 6eda44807 (2026-10-08); the loopback assertions open each browser suite.

**Revisit** If the suites ever need a remote staging server (then a separate, explicit opt-in).
