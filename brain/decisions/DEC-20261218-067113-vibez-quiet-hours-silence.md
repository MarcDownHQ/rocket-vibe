# DEC-20261218-067113 Do not disturb silences, it does not defer

**Kind** Rule

**Status** active

**Who** unknown, recorded in 16f357da2.

**When** 2026-10-10

**What** A Vibez message sent during quiet hours or a mute never pushes later; the window is stored with its own time zone, and preference fields absent from a request are kept.

**Why** A morning burst of stale notifications would be worse than the unread count the apps already show; the server judges the window without the device; older clients must not wipe the new fields.

**Where** `apps/server/src/profiles.rs`; `apps/server/migrations/0055_quiet_hours.sql`; `apps/mobile/lib/quiet.ts#quietNow`; `apps/desktop/crates/rv-core/src/native/quiet.rs`; `apps/web/src/quiet.ts#quietNow`; `apps/mobile/ui/doNotDisturb.tsx`; `apps/mobile/ui/nativePreferences.ts`; `apps/desktop/macos/Sources/RocketVibeKit/MyProfileModel.swift`.

**Tests** `apps/server/src/push/tests.rs` (push_skips_quiet_hours_and_a_mute_while_a_delivered_push_stays_read, quiet_hours_are_validated_kept_when_absent_and_read_back); `apps/mobile/lib/quiet.test.ts`; `apps/web/tests/quiet.test.ts`; `apps/web/tests/quiet.mjs`.

**Evidence** Moved from brain/decisions.md, section 'Push'.

**Revisit** If people ask for a digest after quiet hours.
