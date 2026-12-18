# DEC-20261218-79afef Web client is server-delivered, single-account, with browser E2EE

**Kind** ADR

**Status** active

**Who** The maintainer chose the server-delivered client and its scope (2026-10-08) and requested usable browser E2EE (2026-10-09).

**When** 2026-10-08

**What** The web client is served by the Vibez server, signs into only that service and one account (no account rail), uses GTK as visual reference, and does E2EE with the shared Rust MLS engine in a dedicated WASM worker; the server never gets private plaintext or keys.

**Why** A browser client must reach the serving server only; reusing the Rust engine keeps one MLS implementation; installed clients keep their wider capabilities.

**Where** `apps/web/src/app.ts#App` `apps/web/src/crypto/worker.ts` `crates/rv-crypto-web/src/lib.rs` `docs/WEB_E2EE.md` `docs/rfcs/0005-web-client.md` `apps/web/src/session.ts#retireAccounts`

**Tests** `apps/web/tests/e2ee.mjs` `apps/web/tests/crypto-browser.mjs` `.github/workflows/web-crypto.yml` `apps/web/tests/session.test.ts` `apps/web/tests/sessions.mjs`

**Evidence** Moved from brain/decisions.md, section 'Web scope, 2026-10-08'. 6eda44807 (2026-10-08); the temporary encryption exclusion was superseded on 2026-10-09 (0491bc3fc).

**Revisit** If browser storage gains a native-keyring-grade anti-rollback anchor, or multi-account web is requested.

**Alternatives** A multi-server web client; a web client without E2EE.

**Consequences** Browser profile storage has no independent anti-rollback anchor; trust rests on the code the server delivers (docs/WEB_E2EE.md).
