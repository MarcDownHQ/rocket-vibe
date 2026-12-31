# DEC-20261231-89e7ae Rocket.Chat room sync follows the foreground connection attempt

**Kind** Rule

**Status** active

**Who** The implementing agent chose the recovery policy.

**When** 2026-12-31

**What** The mobile reconnect driver cancels obsolete reads on suspend, stop, failure or replacement. A cancelled attempt incurs no retry delay. Rocket.Chat uses one signal for both delta passes and a parallel profile read. Only the current attempt may save that profile.

**Why** A pending profile can delay rooms and unread counts through a whole rate-limit window. An abandoned delta holds the single reconnect slot after the app returns.

**Where** `apps/mobile/lib/reconnect.ts#Reconnector`, `apps/mobile/ui/sync.tsx#SyncProvider`, `packages/provider-api/src/provider.ts#Provider`, `apps/mobile/providers/rocketchat/index.ts#createRcProvider`, `apps/mobile/lib/catchUp.ts#catchUpGlobal`, `apps/mobile/lib/myProfile.ts#readMyIdentity`.

**Tests** `apps/mobile/lib/catchUp.test.ts`, `apps/mobile/lib/reconnect.test.ts`.

**Evidence** On 12ef33a1c a stalled profile kept global activity on and suspend left the request pending. The tests cover the two delta reads, superseded profiles, a 429 sleep and immediate resume.

**Revisit** Revisit when the provider changes its delta or profile lifecycle.
