# DEC-20261218-0fb121 Notification pictures are local files, kept a week

**Kind** Rule

**Status** active

**Who** unknown, implemented in 4cf1372db.

**When** 2026-10-10

**What** The author's photo and the message's image in a desktop notification are fetched with the session's credentials into local PNG files named after their media path (the photo's carrying its version), reused while known, removed after a week unused; a notification waits a bounded time for them and then shows without.

**Why** Windows reads no remote image for an unpackaged app, and the server's media need the session's credentials anyway; a slow picture must not delay the notification.

**Where** `apps/desktop/crates/rv-desktop/src/notifications/pictures.rs`

**Tests** `apps/desktop/crates/rv-desktop/src/notifications/pictures.rs`

**Evidence** Commit 4cf1372db (2026-10-10, rich Windows notifications with quick actions). Inline tests in pictures.rs.

**Revisit** If the app ships packaged (MSIX) on Windows, where remote images may be allowed.
