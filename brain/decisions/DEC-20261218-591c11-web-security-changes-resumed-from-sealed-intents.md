# DEC-20261218-591c11 Web security changes resume from sealed intents

**Kind** Rule

**Status** active

**Who** unknown, implemented in a31ff3850 and f3ab699de to match GTK's recovery of pending security changes.

**When** 2026-10-12

**What** Authenticator setup, enabling, recovery-code regeneration, disabling, the e-mail factor and a sign-in's second-factor challenge each persist their exact operation ids, nonce and candidate, sealed with the private vault's cipher under the account's purge namespace, before any request; after a lost answer, an expired proof or a reload the browser replays that original operation (an accepted enable recovers the exact sealed code bag), Cancel never proves identity or changes factors, and a refused durable save blocks verification and e-mail delivery.

**Why** A second-factor change whose answer was lost must not be redone with new codes or a second mail, and a recovery code shown once must survive the reload that interrupted it.

**Where** `apps/web/src/security-intents.ts#recoverFactor` `apps/web/src/security-vault.ts#securityVault` `apps/web/src/factor-auth.ts#finishFactorAuth` `apps/web/src/factor-auth-vault.ts#factorAuthVault` `apps/web/src/security.ts#securitySettings` `apps/web/src/email.ts#emailSettings`

**Tests** `apps/web/tests/security-intents.test.ts` `apps/web/tests/security-vault.test.ts` `apps/web/tests/security-pending.mjs` `apps/web/tests/security.mjs` `apps/web/tests/factor-auth.test.ts` `apps/web/tests/factor-auth-vault.test.ts` `apps/web/tests/factor-auth.mjs`

**Evidence** a31ff3850 (2026-10-12, 'recover pending security changes like GTK'), f3ab699de (2026-10-12, factor-auth); brain/architecture/web-client.md, 'Media and security'. The desktop's rule is DEC-20261218-4c7ba5.

**Revisit** If the server makes every security operation idempotent on its own, or the vault cipher changes.
