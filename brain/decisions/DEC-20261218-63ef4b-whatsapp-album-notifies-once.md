# DEC-20261218-63ef4b A WhatsApp album notifies once, a burst sounds once

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent after a user report of one notification per photo.

**When** 2026-12-06

**What** The WhatsApp engine stamps album items with their album and announced counts, and each app notifies the first item only ("3 photos"); the freedesktop path chains a room's notifications through the id of the one in flight (`notify::Replacements`), and every backend stays silent for a room's notification within 2 s of its previous one (`notify::Bursts`, the same rule in Swift and the Android WhatsApp notifier).

**Why** WhatsApp sends an album as an `albumMessage` then one message per item, and on Linux the id a notification replaces comes back only when `Notify` answers, so items in the same tick stacked; waiting for the last item is wrong since an item may never come and the counts are known at once.

**Where** `apps/desktop/crates/rv-core/src/notify.rs#Replacements` `apps/desktop/crates/rv-core/src/notify.rs#Bursts` `apps/desktop/crates/rv-gtk/src/notifier.rs` `apps/desktop/macos/Sources/RocketVibe/Notifier.swift` `apps/mobile/modules/whatsapp/android/src/main/java/com/rocketvibe/whatsapp/WhatsAppNotifier.kt` `crates/rv-whatsapp/engine/src/receive.rs` `apps/desktop/crates/rv-core/src/whatsapp_session.rs`

**Tests** `apps/desktop/crates/rv-core/src/notify.rs` `apps/desktop/crates/rv-core/tests/whatsapp.rs` `apps/mobile/modules/whatsapp/android/src/androidTest/java/com/rocketvibe/whatsapp/WhatsAppNotifierTest.kt`

**Evidence** Moved from brain/decisions.md, section 'A WhatsApp album notifies once, a burst sounds once (2026-12-06)'. Commit 92017a8c9. Grouping an album in the timeline is not done yet.

**Revisit** When the timeline groups album items into one message.
