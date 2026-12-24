# DEC-20261224-736b5c Android can keep Slack, Mattermost, kChat and Teams connected in the background

**Kind** Rule

**Status** active

**Who** The maintainer approved an optional background service, off by default because of its battery cost (2026-12-24). The implementing agent chose how it runs.

**When** 2026-12-24

**What** These servers send the app no push. Settings > Notifications offers, per account and off by default, to keep the connection open with the app closed, under a permanent notification whose Stop turns every account off. New messages notify once per conversation: direct messages, and elsewhere the ones that name me. iOS has no equivalent and says so.

**Why** Without a push only a live connection brings a message. The connection reuses the TypeScript providers in a headless task rather than a second implementation in Kotlin.

**Where** `apps/mobile/modules/background/**` `apps/mobile/index.ts` `apps/mobile/ui/backgroundTask.ts` `apps/mobile/ui/shownAccount.ts` `apps/mobile/ui/appInFront.ts` `apps/mobile/ui/settingsCategories.ts` `apps/mobile/ui/teamsCredentials.ts` `apps/mobile/lib/backgroundNotices.ts` `apps/mobile/ui/settingsSections.tsx#BackgroundNotifications` `apps/mobile/lib/notificationId.ts#roomNoticeId`

**Tests** `apps/mobile/lib/backgroundNotices.test.ts` `apps/mobile/ui/settingsCategories.test.ts`

**Evidence** Android 15 limits a `dataSync` service to six hours a day, not a `remoteMessaging` one. React Native's `HeadlessJsTaskService` holds a wake lock for as long as its task runs, so the service starts the task itself and takes a lock of twenty seconds per event.

**Revisit** If one of these servers accepts a push registration from this app.
