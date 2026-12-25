# DEC-20261218-b636ee Interrupted logouts are kept per session

**Kind** Rule

**Status** active

**Who** The maintainer decided, from the 2026-11 review.

**When** 2026-11-30

**What** Interrupted logouts are queued by server and auth token, not by server, and a push token registered again by a live session of that server is no longer unregistered by the replay.

**Why** One entry per server let a second offline logout from the same server overwrite the first session's still-live token, leaving it never revoked.

**Where** `apps/mobile/lib/deferredLogout.ts#sameLogout` `apps/mobile/lib/sessionStore.ts` `apps/desktop/crates/rv-core/src/session.rs#pending_logout_key` `apps/desktop/crates/rv-desktop/src/secrets.rs#replay_logouts` `apps/web/src/logouts.ts#replayLogouts`

**Tests** `apps/mobile/lib/deferredLogout.test.ts` `apps/desktop/crates/rv-core/tests/logout_replay.rs` `apps/web/tests/logouts.test.ts` `apps/web/tests/logout-replay.mjs`

**Evidence** Moved from brain/decisions.md, section 'Interrupted logouts are kept per session, not per server (2026-11-30)'. Commit c2a92806c documents it; the desktop queue predates it (fc943ac42).

**Revisit** If logout ever revokes every session of an account at once.
