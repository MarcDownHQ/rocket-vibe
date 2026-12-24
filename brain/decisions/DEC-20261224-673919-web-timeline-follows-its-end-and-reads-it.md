# DEC-20261224-673919 The web timeline follows its end, and opening a room reads it

**Kind** Rule

**Status** active

**Who** The maintainer reported unread counts that do not clear and a web app that departs from the desktop's design (2026-12-24); an agent chose the mechanism.

**When** 2026-12-24

**What** A web timeline or thread showing its end, within 100 pixels, stays there while its rows grow; a reader who scrolled away is left where they are. A read targets the last message still shown that is neither deleted nor a reply, and is planned again when that message goes before the delay ends. Opening a room focuses its composer, except on a touch screen. A direct message is called after the other person everywhere.

**Why** Images, file previews and link cards load after their message: the timeline ended a few hundred pixels above its end, which is not reading the latest messages, so no read was sent. A hidden composer refused the focus, and GTK gives it.

**Where** `apps/web/src/follow-end.ts` `apps/web/src/app.ts#scheduleRead` `apps/web/src/ui/thread.tsx` `apps/web/src/room-name.ts`

**Tests** `apps/web/tests/reads.mjs` `apps/web/tests/unread.test.ts` `apps/web/tests/room-name.test.ts`

**Evidence** Measured in Chromium against a local server: 306 pixels short after opening a room with previews, no read request, a count that only grew.

**Revisit** If browsers' scroll anchoring keeps a timeline at its end by itself, or rows reserve their final height.
