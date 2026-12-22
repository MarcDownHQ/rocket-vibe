# DEC-20261218-31e900 Mobile screen caches belong to one connection generation and one session

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 93a10ce6d, e6797fb50 and 69200e4a8.

**When** 2026-07-25

**What** A room's history and a thread load once per connection generation (roomLoadedUnder, threadLoadedUnder); these stores and the notification state are leaf modules importing nothing from sync or session, purged by SyncProvider's cleanup; a purge invalidates the captured session token so screen cleanups that run later see their session is dead instead of refilling the purged cache.

**Why** Without the generation guard each reconnection (every return to the foreground, every network flap) replayed chat.getMessage and the whole pagination, four REST calls per thread against a 10 per minute limit; a cross import made a cycle whose resolution depended on module evaluation order, hence on the build mode; cleanups after a purge repopulated a signed-out account's cache.

**Where** `apps/mobile/ui/loadedRooms.ts#roomLoadedUnder` `apps/mobile/ui/loadedThreads.ts#threadLoadedUnder` `apps/mobile/ui/sessionToken.ts#invalidateSessionToken` `apps/mobile/ui/notificationState.ts` `apps/mobile/ui/sync.tsx#SyncProvider`

**Tests** `apps/mobile/ui/loadedRooms.test.ts` `apps/mobile/ui/loadedThreads.test.ts`

**Evidence** Commits 93a10ce6d (2026-07-25, do not reload a loaded room), e6797fb50 (2026-07-28, one catch-up per thread, session token), 69200e4a8 (2026-07-30, notification state outside the tree); brain/architecture/mobile-app.md.

**Revisit** If the screens stop holding module stores, or the transport exposes a session object screens can hold directly.
