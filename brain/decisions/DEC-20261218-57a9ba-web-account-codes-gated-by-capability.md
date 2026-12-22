# DEC-20261218-57a9ba Invitation and recovery codes are offered only where the server advertises them

**Kind** Rule

**Status** active

**Who** unknown, implemented in 027cb9ff5 ('manage account invitations from every app').

**When** 2026-10-12

**What** Accepting an account invitation or redeeming an account recovery code is an anonymous call (`/api/v1/auth/invitations/accept`, `/api/v1/auth/recovery`) made only when discovery advertises `account_invitations` or `account_recovery`, otherwise refused as `unsupported_feature`; issuing and revoking invitations lives in administration and the server refuses it to an ordinary account.

**Why** An older Vibez server lacks these routes, and invitation management is an administrator right the client must not assume.

**Where** `apps/web/src/account-code.ts#accountCodeLogin`

**Tests** `apps/web/tests/account-code.test.ts` `apps/web/tests/admin-invitations.mjs` (real issuance, refresh, cancellation and confirmed revocation; the server refuses an ordinary account)

**Evidence** 027cb9ff5 (2026-10-12); 376da30b6 (2026-10-12) added the administration fixture. Invitation tokens are hashed server-side per DEC-20261218-06045d.

**Revisit** If invitations become open to non-administrators or recovery moves out of anonymous sign-in.
