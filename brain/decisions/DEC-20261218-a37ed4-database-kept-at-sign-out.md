# DEC-20261218-a37ed4 The database is not deleted at sign-out

**Kind** Rule

**Status** active

**Who** unknown, implemented in 69200e4a8 (audit workstream 9).

**When** 2026-07-30

**What** Signing out keeps the account's SQLite file and hides decrypted E2EE plaintext with an UPDATE instead; PRAGMA secure_delete remains an open question.

**Why** Deleting the file hot broke migrations (memoised per file name), could not wait for in-flight writes and raced the 30 s sign-out.

**Where** `apps/mobile/db/upserts.ts#HIDE_ENCRYPTED_MESSAGES`; `apps/mobile/db/upserts.ts#HIDE_ENCRYPTED_PREVIEW`; `apps/mobile/ui/session.tsx`.

**Tests** `apps/mobile/db/upserts.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Data model'. Workstream 9 commit 69200e4a8 (2026-07-30).

**Revisit** When a safe way to close and delete the database at sign-out exists, or if secure_delete is adopted.
