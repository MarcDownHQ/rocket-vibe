# DEC-20261218-6fdf64 Web diagnostics keep a scrubbed ring of 200 events in memory

**Kind** Rule

**Status** active

**Who** unknown, implemented in fa178a91a by the implementing agent.

**When** 2026-10-11

**What** Settings > App > Diagnostics shows and exports the last 200 client-side events kept only in memory; each text is scrubbed before storing (quoted text, e-mail addresses, URL queries and fragments, and any opaque run of 20 or more token characters replaced, 200 characters at most), so no token, message text or name enters it.

**Why** A diagnostics file is meant to be shared with whoever helps, so it must carry what failed and when, never what was said or a secret.

**Where** `apps/web/src/diagnostics.ts#scrub` `apps/web/src/diagnostics.ts#DIAGNOSTICS_KEPT`

**Tests** `apps/web/tests/diagnostics.test.ts`

**Evidence** fa178a91a (2026-10-11, 'replay offline sign-outs, retention, cross-room search, diagnostics'); brain/architecture/web-client.md, 'State and transport'.

**Revisit** If diagnostics must survive a reload (then they need a stored, purged ring) or server-side error reports appear.
