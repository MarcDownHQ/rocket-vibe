# DEC-20261218-6d63d5 Web API calls stay on the serving origin and a rejection retires only its own token

**Kind** Rule

**Status** active

**Who** unknown, implemented in 6eda44807 by the implementing agent.

**When** 2026-10-08

**What** `Api` sends REST only to the origin that served the page, never with cookies, and omits the bearer from anonymous discovery and login; only a native authenticated `session_rejected` answer to a request made with the current token expires the session, so a late rejection of a renewed or replaced token signs nobody out; path segments are encoded through `segment` and a stale delivery lease refetches a read with bounded retries without replaying a mutation.

**Why** The client is served by the one Vibez server it talks to (DEC-20261218-79afef): a bearer must never reach another origin, and a slow answer to an old token must not sign out the session that replaced it.

**Where** `apps/web/src/api.ts#Api` `apps/web/src/api.ts#segment` `apps/web/src/api.ts#ApiError`

**Tests** `apps/web/tests/api.test.ts` (API access never sends a bearer to a foreign origin, only a native authenticated rejection expires the active bearer)

**Evidence** 6eda44807 (2026-10-08); brain/architecture/web-client.md, 'State and transport'.

**Revisit** If the web client ever talks to a second origin (a separate media host or API domain).
