# DEC-20261220-ce0123 Confirm WhatsApp group video invitations

**Kind** Rule

**Status** active

**Who** The maintainer requested WhatsApp group video calls. The implementing agent chose the invitation and media handling.

**When** 2026-12-20

**What** From a group chat, offer a whole-group call for up to 31 other members or let the caller select people. Require a subset in larger groups. Pass the exact confirmed IDs to the engine and check membership again before dialing.

**Why** Opening a picker must never ring anyone. A larger roster or a stale selection must never silently add recipients.

**Where** `apps/desktop/crates/rv-core/src/i18n.rs` `apps/desktop/crates/rv-core/src/whatsapp.rs` `apps/desktop/crates/rv-core/src/whatsapp_session.rs` `apps/desktop/crates/rv-ffi/src/background.rs` `apps/desktop/crates/rv-ffi/src/whatsapp.rs` `apps/desktop/crates/rv-gtk/src/chat.rs` `apps/desktop/crates/rv-gtk/src/chat_whatsapp.rs` `apps/desktop/crates/rv-gtk/src/native_call.rs` `apps/desktop/crates/rv-gtk/src/smoke/whatsapp.rs` `apps/desktop/crates/rv-gtk/src/window.rs` `apps/desktop/macos/Sources/RocketVibe/RoomView.swift` `apps/mobile/app/call/[callId].tsx` `apps/mobile/lib/call.ts` `apps/mobile/ui/messages.ts` `apps/mobile/ui/roomHeader.tsx` `packages/provider-api/src/calls.ts` `packages/provider-whatsapp/src/frames.ts` `packages/provider-whatsapp/src/index.ts` `crates/rv-whatsapp/engine/src/group_calls.rs`

**Tests** `apps/desktop/crates/rv-core/tests/support/fake_whatsapp_sidecar.rs` `apps/desktop/crates/rv-core/tests/whatsapp.rs` `apps/desktop/crates/rv-gtk/src/smoke/whatsapp.rs` `packages/provider-whatsapp/src/calls.test.ts` `crates/rv-whatsapp/engine/src/group_calls.rs`

**Evidence** [WhatsApp group video calls](https://faq.whatsapp.com/694650704942053?cms_platform=android) and [selecting participants](https://blog.whatsapp.com/improved-calling-this-holiday-season?lang=en) describe the 32-person limit and group selection.

**Revisit** When WhatsApp changes its group limit or adds different invitation modes.
