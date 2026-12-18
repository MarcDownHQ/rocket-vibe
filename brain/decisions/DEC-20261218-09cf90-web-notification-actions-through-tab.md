# DEC-20261218-09cf90 Web notification buttons act through a tab

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in a65ed108e.

**When** 2026-10-11

**What** The service worker holds no session: it hands each notification click to a live tab (or opens one and waits for sign-in) which calls the API with its own token; notification pictures are data URLs drawn in the page; buttons come in the order Mark as read, Like, Reply.

**Why** Giving the worker the token would put the bearer token in a long-lived context sign-out and rotation do not reach; the system fetches icon and image without the session; browsers show two buttons and a plain click already opens the composer.

**Where** `apps/web/src/notifications.ts#noteWorker` `apps/web/src/notifications.ts#pictureData` `apps/web/src/notifications.ts#noteActions` `apps/web/scripts/build-shell.mjs`

**Tests** `apps/web/tests/notifications.test.ts` `apps/web/tests/notifications.mjs`

**Evidence** Moved from brain/decisions.md, section 'Web notification buttons act through a tab, 2026-10-11'. a65ed108e (2026-10-11), brain c6c0bad3d.

**Revisit** If browsers let a service worker share a revocable session safely, or acting with no tab open is requested.
