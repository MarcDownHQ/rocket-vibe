# DEC-20261218-d1b865 Reminders stay on the device

**Kind** Rule

**Status** active

**Who** The maintainer.

**When** 2026-10-11

**What** 'Remind me' reminders are stored and fired on the device, never on a server; mobile hands each to the system so it fires with the app closed, while desktop and web fire a missed one at next start.

**Why** It works on every server kind (Rocket.Chat has no such feature), needs no protocol, and tells no server what one wants to be reminded of; the accepted cost is no sharing between devices.

**Where** `apps/mobile/ui/reminders.ts#setReminder` `apps/mobile/lib/reminders.ts` `apps/mobile/db/migrations/0030_reminders.sql` `apps/desktop/crates/rv-core/src/reminders.rs#Reminders.take_due` `apps/web/src/reminders.ts#due` `apps/desktop/crates/rv-ffi/src/reminders.rs` `apps/desktop/crates/rv-gtk/src/reminders.rs` `apps/mobile/app/remind-me.tsx` `apps/mobile/app/reminders.tsx` `apps/desktop/macos/Sources/RocketVibe/Reminders.swift` `apps/desktop/macos/Sources/RocketVibeKit/RemindersModel.swift`

**Tests** `apps/mobile/lib/reminders.test.ts` `apps/desktop/crates/rv-core/src/reminders.rs` (due_reminders_fire_once_with_their_link_and_late_ones_are_dropped) `apps/web/tests/reminders.test.ts` `apps/web/tests/reminders.mjs` `apps/desktop/crates/rv-gtk/src/smoke/reminders.rs`

**Evidence** Moved from brain/decisions.md, section 'Reminders on the device, 2026-10-11'. Brain 1795eb531 (2026-10-11).

**Revisit** If users need reminders shared between devices and a server-side store becomes acceptable.
