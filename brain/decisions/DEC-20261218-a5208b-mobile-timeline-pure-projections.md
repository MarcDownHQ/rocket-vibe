# DEC-20261218-a5208b The mobile timeline is a pure projection throttled to 200 ms

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 186903aab and be3b713a2.

**When** 2026-07-31

**What** The room list is drawn from newest-first rows through pure, tested projections (the unread bar before the oldest unread, day separators, bursts grouped with repeated times hidden and integration authors kept apart, the new-messages pill, the back-to-latest button beyond one screen), and the projection is throttled to 200 ms so a burst of arrivals shifts the inverted list once.

**Why** Logic kept out of the components runs under the Node tests while the .tsx stays untested; an unthrottled projection jumped the list at every message of a burst.

**Where** `apps/mobile/ui/unreadBar.ts#insertUnreadBar` `apps/mobile/ui/daySeparator.ts#insertDaySeparators` `apps/mobile/ui/messageGrouping.ts#continuationIds` `apps/mobile/ui/newMessagesPill.ts#nextPillState` `apps/mobile/ui/backToLatest.ts` `apps/mobile/ui/smoothedData.ts#smoothingDecision`

**Tests** `apps/mobile/ui/unreadBar.test.ts` `apps/mobile/ui/daySeparator.test.ts` `apps/mobile/ui/messageGrouping.test.ts` `apps/mobile/ui/newMessagesPill.test.ts` `apps/mobile/ui/backToLatest.test.ts` `apps/mobile/ui/smoothedData.test.ts`

**Evidence** Commits 186903aab (2026-07-31, tests where the code had none), be3b713a2 (2026-08-01, grouped bursts), abfb3137f (2026-09-29, back to latest), 4122ddb63 and 9416329c5 (2026-10-08, the pill); brain/features/room-view.md, section Projections.

**Revisit** If the timeline moves to a list that computes separators natively, or rv-core's timeline rules become shared with mobile.
