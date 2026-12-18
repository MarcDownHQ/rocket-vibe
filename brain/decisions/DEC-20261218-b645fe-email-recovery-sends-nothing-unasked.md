# DEC-20261218-b645fe Email recovery sends nothing until asked

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 2b46b4824.

**When** 2026-10-02

**What** The sign-in form's email recovery keeps only a safe snapshot in React state; the original request stays private, and neither mounting nor the retry countdown sends a network request.

**Why** Recovery mails are rate-limited and counted against the account; a remount or countdown must not spend that budget or expose the request.

**Where** `apps/mobile/ui/nativeEmailRecovery.tsx#NativeEmailRecovery`

**Tests** `apps/mobile/providers/vibez/emailRecoveryVault.test.ts`

**Evidence** Commit 2b46b4824 (2026-10-02, email recovery in the sign-in forms).

**Revisit** If recovery moves to a flow without a resend countdown.
