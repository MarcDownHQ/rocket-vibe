# DEC-20261229-f41301 Mobile update notice

**Kind** Rule

**Status** active

**Who** The maintainer reported the navigation problem. The implementation chooses when to hide the notice.

**When** 2026-12-29

**What** Opening an update from the mobile notice adds at most one screen for consecutive taps. The notice stays hidden on the update page and in Settings > App.

**Why** The notice covered install controls and each tap added another screen that required a separate Back action.

**Where** `apps/mobile/ui/appUpdates.tsx` navigates to the destination selected by `apps/mobile/lib/appUpdates.ts`.

**Tests** `apps/mobile/lib/appUpdates.test.ts` covers the update page, app settings, other settings, chat and login.

**Evidence** The root host stays mounted across navigation. Both destinations already render the shared update card.

**Revisit** When the routes that display the update card change.
