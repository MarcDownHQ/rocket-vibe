# DEC-20261218-7b69f1 Credentials never leave the mobile process in a URL

**Kind** Rule

**Status** active

**Who** Unknown who asked; the security fix landed in 2b11bdebe.

**When** 2026-07-28

**What** A protected file or avatar URL (it carries `rc_uid` and `rc_token`) is only consumed inside the process: a file attachment is downloaded into the cache and shared as that local copy through the FileProvider, never as its authenticated server URL, and links leave the app only through `openExternalLink`, whose `canLeaveProcess` refuses any URL that is not http, https or `mailto:` or that carries our credentials.

**Why** Rocket.Chat's protected-file middleware authenticates by query, so an opened or shared URL would hand a token worth the whole account to another app, the browser, its history and its sync; the guard makes a reintroduced leak fail instead of leaking silently.

**Where** `apps/mobile/lib/attachment.ts#openAttachment` `apps/mobile/lib/attachment.ts#downloadAttachment` `apps/mobile/lib/externalLink.ts#canLeaveProcess` `apps/mobile/lib/externalLink.ts#carriesCredentials` `apps/mobile/ui/externalLink.ts#openExternalLink` `apps/mobile/ui/attachment.ts`

**Tests** `apps/mobile/lib/attachment.test.ts` `apps/mobile/lib/externalLink.test.ts`

**Evidence** 2b11bdebe (2026-07-28, "zero secret outside the process, the four leaks of workstream 3"); `lib/fichierJoint.ts` and `lib/lienExterne.ts` were renamed in 0dd3a645d; brain/features/room-view.md; FileUpload_ProtectFiles fact in brain/architecture/rocket-chat-facts.md.

**Revisit** If Rocket.Chat authenticates protected files by header or cookie or serves them through short-lived signed URLs, or if a new path opens message URLs outside the app.
