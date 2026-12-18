# DEC-20261218-cdff2c Windows custom notification cards are opt-in

**Kind** Rule

**Status** active

**Who** Not recorded; implemented in ebc133072.

**When** 2026-10-11

**What** On Windows the GTK app can show its own notification cards (GTK widgets, Win32 tool-window placement and explicit reply focus) instead of system toasts; system stays the default and custom cards still obey the OS quiet state.

**Why** Cards allow RocketVibe's theme and actions without a WebView or UI kit; system notifications keep the Windows Notification Center history.

**Where** `apps/desktop/crates/rv-gtk/src/notifier.rs#custom_enabled` `apps/desktop/crates/rv-gtk/src/notifier/custom.rs#Backend` `apps/desktop/crates/rv-native/src/windows_notification.rs#notification_prepare` `apps/desktop/crates/rv-native/src/lib.rs#quiet`

**Tests** `.github/workflows/notification-cards.yml` launches real cards on Windows through the smoke in `apps/desktop/crates/rv-gtk/src/notifier/custom.rs`

**Evidence** Moved from brain/decisions.md, section 'Windows notification appearance'. ebc133072 (2026-10-11), brain 45bc3a715.

**Revisit** If Windows toasts gain theming, or cards lose Notification Center integration users miss.
