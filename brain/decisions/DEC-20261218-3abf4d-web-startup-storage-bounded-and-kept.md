# DEC-20261218-3abf4d Web startup storage waits ten seconds and never deletes to unblock

**Kind** Rule

**Status** active

**Who** unknown, implemented in aac0ed47c by the implementing agent.

**When** 2026-10-12

**What** Startup opens the `vibez-web` IndexedDB with a ten-second bound; a schema upgrade blocked by another tab offers localized instructions to close other Vibez tabs and Retry, without deleting accounts, drafts or cache; a failed open releases the cached promise, a late request aborts its obsolete upgrade or closes the resulting connection, and the live connection closes on `versionchange` so another tab can upgrade.

**Why** A hung or blocked open used to leave a blank screen forever, and deleting the database to get past it would lose unsent drafts and queued work.

**Where** `apps/web/src/store.ts#StorageOpenError`

**Tests** `apps/web/tests/startup-storage.mjs` (holds a real version-5 connection, retries after release, keeps a draft sentinel, releases a later version-7 upgrade in English and French) `apps/web/tests/shell-parity.mjs`

**Evidence** aac0ed47c (2026-10-12, 'recover startup and isolate parity test fixtures'); brain/architecture/web-client.md, 'State and transport'.

**Revisit** If IndexedDB is replaced (OPFS SQLite) or schema upgrades stop needing exclusive access.
