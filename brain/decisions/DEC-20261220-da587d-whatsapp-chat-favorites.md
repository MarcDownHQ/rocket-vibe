# DEC-20261220-da587d WhatsApp chat favorites follow the phone

**Kind** ADR

**Status** active

**Who** The maintainer requested synced favorites with edits only after the phone list is known. The implementing agent chose the conflict guard, cached display and gestures.

**When** 2026-12-20

**What** Keep the complete ordered WhatsApp favorites action in the linked device engine. Use the sealed cache for display only. Request a regular_high snapshot when the list is unknown at connection. Require a live, well-formed list, even if explicitly empty, to add or remove a chat. Serialize changes, verify the original list under the collection lock and stop on conflict. Right-click on desktop or long-press on mobile.

**Why** WhatsApp replaces every favorite in one write. Reconstructing the list from visible rooms or retrying against a later version could erase entries from another device.

**Where** `apps/desktop/crates/rv-core/src/i18n.rs` `apps/desktop/crates/rv-core/src/whatsapp.rs` `apps/desktop/crates/rv-core/src/whatsapp_session.rs` `apps/desktop/crates/rv-ffi/src/whatsapp.rs` `apps/desktop/crates/rv-gtk/src/chat.rs` `apps/desktop/crates/rv-gtk/src/chat_whatsapp.rs` `apps/desktop/macos/Sources/RocketVibe/ChatView.swift` `apps/mobile/app/index.tsx` `apps/mobile/ui/messages.ts` `crates/rv-whatsapp/engine/src/engine.rs` `crates/rv-whatsapp/engine/src/favorites.rs` `crates/rv-whatsapp/engine/src/lib.rs` `crates/rv-whatsapp/engine/src/projection.rs` `crates/rv-whatsapp/engine/src/wire.rs` `crates/rv-whatsapp/src/client/app_state.rs` `crates/rv-whatsapp/src/features/chat_actions.rs` `packages/provider-whatsapp/src/frames.ts` `packages/provider-whatsapp/src/index.ts` `packages/provider-whatsapp/src/projection.ts`

**Tests** `apps/desktop/crates/rv-core/tests/support/fake_whatsapp_sidecar.rs` `apps/desktop/crates/rv-core/tests/whatsapp.rs` `apps/desktop/crates/rv-gtk/src/smoke/whatsapp.rs` `crates/rv-whatsapp/engine/src/favorites.rs` `crates/rv-whatsapp/engine/tests/device.rs` `crates/rv-whatsapp/src/client/app_state.rs` `packages/provider-whatsapp/src/projection.test.ts`

**Evidence** The vendored `crates/rv-whatsapp/src/features/favorites.rs` dispatches the entire ordered list on each update. Its empty action explicitly clears the list.

**Revisit** When WhatsApp offers per-chat edits or a reliable signal for accounts that have never had favorites.

**Alternatives** Local stars diverge from the phone. Treating a missing action as an empty list risks data loss.

**Consequences** An account without a favorites action needs a change on the phone first. The clients retain their usual unread and activity ordering. Existing caches load with no editable list.
