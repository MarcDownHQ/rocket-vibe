# DEC-20261218-ae8e66 A decrypted file keeps its type only when the server would serve it

**Kind** Rule

**Status** active

**Who** unknown, implemented in c2bb5e3d8 from the 2026-11-29 security review (fix/review-hardening).

**When** 2026-11-29

**What** A decrypted or protected file's blob takes its declared MIME type only when it is on the plain-upload allowlist (`servableType`); anything else, HTML and SVG included, becomes `application/octet-stream`.

**Why** The sender chooses the declared type: a same-origin blob typed as HTML would run script with the user's session.

**Where** `apps/web/src/media-format.ts#servableType` `apps/web/src/media-format.ts#humanSize`

**Tests** `apps/web/tests/media-format.test.ts`

**Evidence** c2bb5e3d8 (2026-11-29, 'serve decrypted files only with allowed types, allow GIPHY images, forbid form actions'); brain/architecture/web-client.md, 'Delivery and design'.

**Revisit** If the server's plain-upload allowlist changes (keep the two lists equal).
