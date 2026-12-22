# DEC-20261218-accc0d Server administration is a separate screen

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-07

**What** An administrator gets Dashboard, Moderation, Rooms and Users on a screen of its own, reached from the server rail's menu and from a link under the settings, both shown only to an administrator; each app maps both providers to one client admin model so each screen is written once.

**Why** Administration acts on other people and on the server, not on the user's own account, so it does not belong among the user's settings.

**Where** `apps/mobile/app/admin/*.tsx`; `apps/mobile/ui/adminAccess.ts`; `apps/mobile/lib/admin.ts`; `apps/desktop/crates/rv-core/src/admin.rs#Admin`; `apps/desktop/crates/rv-gtk/src/admin.rs`; `apps/desktop/macos/Sources/RocketVibe/AdminView.swift`; `apps/desktop/macos/Sources/RocketVibeKit/AdminModel.swift`. `apps/desktop/crates/rv-ffi/src/admin.rs` `apps/desktop/crates/rv-gtk/src/admin_emoji.rs` `apps/desktop/crates/rv-gtk/src/admin_invitations.rs`; `apps/web/src/admin.ts#administration`; `apps/web/src/admin-actions.ts`; `apps/web/src/admin-format.ts#newerVersion`; `apps/web/src/ui/admin-dashboard.tsx#adminDashboard`; `apps/mobile/providers/vibez/admin.ts`; `apps/mobile/ui/adminIcon.tsx`; `apps/mobile/ui/adminKit.tsx`; `apps/mobile/ui/adminLimits.tsx`

**Tests** `apps/mobile/lib/admin.test.ts`; `apps/desktop/crates/rv-core/tests/admin.rs`; `apps/desktop/crates/rv-gtk/src/smoke/admin.rs`; `apps/mobile/providers/vibez/admin.test.ts`; `apps/mobile/providers/vibez/adminTransport.test.ts`; `apps/desktop/macos/Tests/RocketVibeKitTests/AdminTests.swift`.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Recorded in f9b97dc32.

**Revisit** If administration grows beyond what one screen per app can hold, or a provider without an admin API is added.
