# DEC-20270101-e22743 Teams mobile request limits

**Kind** Rule

**Status** active

**Who** The maintainer requested reliable Teams calls. The implementing agent chose separate mobile and desktop changes.

**When** 2027-01-01

**What** On mobile, cap a calling request at 15 seconds or 45 seconds for a lease poll, including token lookup, a single retry after HTTP 401 and the response body. Handle terminal events outside the ordinary signalling queue and abort requests owned by the finished call. Leave has its own deadline.

**Why** A blocked media offer could prevent a remote hang-up reaching the engine. A lost rejection request left the caller ringing while the local prompt disappeared.

**Where** `apps/mobile/lib/teamsRings.ts`, `apps/mobile/ui/messages.ts`, `apps/mobile/ui/teamsRings.ts`, `packages/provider-teams/src/calls.ts`, `packages/provider-teams/src/client.ts`, `packages/provider-teams/src/running.ts`.

**Tests** `apps/mobile/lib/teamsRings.test.ts`, `packages/provider-teams/src/reliability.test.ts`, `packages/provider-teams/src/running.test.ts`.

**Evidence** A fake clock checks both deadlines. A stalled address update, media offer and lease poll are cancelled together on remote or local hang-up. Only a local exit posts leave. A declined invitation treats 404 and 410 as already gone and reports other failures.

**Revisit** Bring the same guarantees to the desktop call loop. Verify the limits during real network changes.
