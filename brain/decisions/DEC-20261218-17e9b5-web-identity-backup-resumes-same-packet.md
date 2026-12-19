# DEC-20261218-17e9b5 A refused identity backup resumes the same encrypted packet

**Kind** Rule

**Status** active

**Who** unknown, implemented in a7bdaef35; GTK resumes from its pending row the same way.

**When** 2026-10-12

**What** When publishing, resuming or cancelling an identity backup is refused with `reauthentication_required`, the web keeps its protected original intent: it rereads the checkpoint, asks for the password through `recentProof`, then resumes that same encrypted packet instead of preparing a new one; a dismissed proof leaves 'Resume confirmation' across reloads.

**Why** Preparing a new packet after a refusal could publish a different backup from the one the user confirmed, or leave two.

**Where** `apps/web/src/crypto/settings-controls.ts#settleBackup` `apps/web/src/security.ts#recentProof`

**Tests** `apps/web/tests/crypto-recovery.mjs` `apps/web/tests/crypto-recovery-helper.mjs`

**Evidence** a7bdaef35 (2026-10-12, 'renew identity proof to publish the original encrypted backup'); brain/architecture/web-client.md, 'Media and security'.

**Revisit** If the server stops requiring a recent proof to publish a backup.
