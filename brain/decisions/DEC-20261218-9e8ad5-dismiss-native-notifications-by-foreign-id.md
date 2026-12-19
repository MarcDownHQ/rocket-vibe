# DEC-20261218-9e8ad5 JS dismisses native notifications through expo foreign ids

**Kind** Rule

**Status** active

**Who** Unknown who asked; implemented in 128d0ce60.

**When** 2026-07-31

**What** A room's notification posted by the Kotlin push service (`notify(rid.hashCode(), ...)`, no tag) is removed from JS by passing `expo-notifications://foreign_notifications?id=<hash>` to `dismissNotificationAsync`, the hash being Java's `String.hashCode` reproduced in signed 32-bit arithmetic.

**Why** It is the only bridge from JS to a notification our native code posted; the identifier form is read in expo's `ExpoPresentationDelegate.parseNotificationIdentifier`, an internal shape with no API guarantee.

**Where** `apps/mobile/lib/notificationId.ts#roomNotificationId` `apps/mobile/lib/notificationId.ts#hashCodeJava`

**Tests** `apps/mobile/lib/notificationId.test.ts`

**Evidence** 128d0ce60 (2026-07-31). Listed in brain/architecture/rocket-chat-facts.md among the three internal expo shapes the native push path depends on.

**Revisit** Revisit on every expo-notifications upgrade, or if the native service starts tagging its notifications.
