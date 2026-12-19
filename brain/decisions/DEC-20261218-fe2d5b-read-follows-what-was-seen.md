# DEC-20261218-fe2d5b A read is sent only for a message seen on screen

**Kind** Rule

**Status** active

**Who** Unknown; implemented in 0a2147b6b (mobile) and 656d8cb04 (web) by the implementing agent.

**When** 2026-10-02

**What** The read position follows the newest message observed on screen while the view is active and visible, armed after 1.5 s of attention: mobile saves it at most every 10 s and flushes it when the view goes inactive, the web (`scheduleRead`) captures the newest rendered root message and the membership once and rechecks account, room, membership, visibility and scroll position before sending, one read request at a time; arrivals neither postpone the timer nor move its target, a pending timer never substitutes the newest cached message for the one it was armed for, a visible message on a short timeline is read without scrolling, and an open settings dialog keeps the chat behind it unread.

**Why** A read must mean the user saw the message: marking the newest cached message read, or reading through a hidden tab, a modal or a membership change during the wait, would claim messages the user never saw.

**Where** `apps/mobile/ui/observedRead.ts#ObservedRead` `apps/web/src/app.ts#scheduleRead`

**Tests** `apps/mobile/ui/observedRead.test.ts` `apps/mobile/providers/vibez/readStates.test.ts` `apps/web/tests/reads.mjs`

**Evidence** Commits 0a2147b6b (2026-10-02, visible observations) and 656d8cb04 (2026-10-09, 'mark observed incoming messages read without scrolling'); brain/architecture/web-client.md, 'State and transport'.

**Revisit** If read state moves to an explicit user action, or the server offers per-message seen events that make the client timer unnecessary.
