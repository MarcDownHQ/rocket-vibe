# DEC-20261218-c7e5a2 Private conversations stay outside the web client's ordinary model

**Kind** Rule

**Status** active

**Who** The maintainer requested browser E2EE (DEC-20261218-79afef); keeping private state in its own worker-backed view was the implementing agent's choice, implemented in c7a0f7c5f.

**When** 2026-10-09

**What** An encrypted room's messages, drafts and decrypted media live only in `PrivateChat` and the crypto worker, never in the ordinary model, its IndexedDB cache, the outbox or diagnostics; decrypted media URLs exist only in the live view, and a device that is unsupported or not yet approved keeps the room locked (no history, composer, attachments, recording or calls) across reloads.

**Why** The ordinary cache is not sealed: anything private written there would survive outside the vault and its purge.

**Where** `apps/web/src/crypto/chat.ts#PrivateChat` `apps/web/src/crypto/panels.ts#encryptedRoom` `docs/WEB_E2EE.md`

**Tests** `apps/web/tests/locked.mjs` `apps/web/tests/e2ee.mjs`

**Evidence** c7a0f7c5f (2026-10-09); brain/architecture/web-client.md, 'Media and security'.

**Revisit** If a sealed ordinary cache arrives that could hold private rows under the vault key.
