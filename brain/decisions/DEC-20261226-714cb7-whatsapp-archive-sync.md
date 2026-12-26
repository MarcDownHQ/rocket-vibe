# DEC-20261226-714cb7 WhatsApp archive sync

**Kind** ADR

**Status** active

**Who** The maintainer reported that WhatsApp archive state was ignored. The implementing agent chose the presentation, notification policy and upgrade path.

**When** 2026-12-26

**What** Seed each chat's archive state from history and follow linked-device archive actions. Keep the state and the phone's automatic unarchive preference in the sealed projection. Request a regular_low snapshot for a pre-upgrade cache on connection and retry on a later connection if unsuccessful. Replay archive flags before messages. Put archived chats in a section folded by default, outside Favorites and Unread. Suppress message notifications and retain unread counts for restoration. Only a new incoming message after the archive can bring a chat back automatically, and only with explicit auto-unarchive enabled.

**Why** A linked account can already have consumed the original archive events. History and duplicate messages can arrive after a newer action. The user still needs to find old conversations without having to manage a second archive.

**Where** `apps/desktop/crates/rv-core/src/collapsed_sections.rs` `apps/desktop/crates/rv-core/src/i18n.rs` `apps/desktop/crates/rv-core/src/rooms.rs` `apps/desktop/crates/rv-core/src/whatsapp.rs` `apps/desktop/crates/rv-core/src/whatsapp_session.rs` `apps/desktop/crates/rv-gpui/src/sidebar.rs` `apps/desktop/crates/rv-gtk/src/chat.rs` `apps/desktop/macos/Sources/RocketVibe/ChatView.swift` `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift` `apps/mobile/app/index.tsx` `apps/mobile/modules/whatsapp/android/src/main/java/com/rocketvibe/whatsapp/WhatsAppNotifier.kt` `apps/mobile/modules/whatsapp/ios/WhatsAppDelegate.swift` `apps/mobile/ui/homeSections.ts` `apps/mobile/ui/messages.ts` `crates/rv-whatsapp/engine/src/engine.rs` `crates/rv-whatsapp/engine/src/projection.rs` `crates/rv-whatsapp/engine/src/receive.rs` `crates/rv-whatsapp/engine/src/wire.rs` `packages/provider-whatsapp/src/frames.ts` `packages/provider-whatsapp/src/projection.ts`

**Tests** `apps/desktop/crates/rv-core/src/collapsed_sections.rs` `apps/desktop/crates/rv-core/src/whatsapp.rs` `apps/desktop/crates/rv-core/tests/support/fake_whatsapp_sidecar.rs` `apps/desktop/crates/rv-gtk/src/smoke/whatsapp.rs` `apps/mobile/modules/whatsapp/android/src/androidTest/java/com/rocketvibe/whatsapp/WhatsAppNotifierTest.kt` `apps/mobile/ui/homeSections.test.ts` `crates/rv-whatsapp/engine/src/engine.rs` `crates/rv-whatsapp/engine/src/projection.rs` `crates/rv-whatsapp/engine/src/receive_tests.rs` `packages/provider-whatsapp/src/projection.test.ts`

**Evidence** The vendored `crates/rv-whatsapp/wacore/appstate/src/schemas.rs` assigns both actions to regular_low. The event definitions in `crates/rv-whatsapp/wacore/src/types/events.rs` describe the inverted setting. Synthetic events cover the projection and clients.

**Alternatives** Omitting chats from the room list altogether would also prevent opening them through the desktop room model. Local archive edits would need a separate write path.

**Consequences** Existing cache files remain readable. Restoration depends on the state WhatsApp supplies. Mobile requires a native rebuild. Archive changes are made in WhatsApp.

**Revisit** When WhatsApp adds a more targeted way to restore previously consumed archive actions or the clients gain archive writes.
