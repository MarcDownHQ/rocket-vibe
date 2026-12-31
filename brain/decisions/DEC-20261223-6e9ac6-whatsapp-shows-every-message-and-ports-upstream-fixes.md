# DEC-20261223-6e9ac6 WhatsApp shows every message, and takes upstream fixes one by one

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of a provider audit to be fixed, with a clear placeholder for any message kind the apps cannot render (2026-12-23). The implementing agent chose the rules below.

**When** 2026-12-23

**What** Every wrapper around a message is peeled, and what the apps do not draw is named with its words. A member's deletion of someone else's message needs the server's admin stamp; the phone's history is trusted. An offer the offline queue held under 30 seconds rings, and one that does not say how long stays missed. A stored app-state key is never replaced by a different one. Fixes are ported from whatsapp-rust one by one and listed in `VENDOR.md`, without a wholesale sync; since [DEC-20261231-8a3647](DEC-20261231-8a3647-whatsapp-clean-room-engine.md) only those that keep WhatsApp working or fix a security flaw. Behaviour learnt from whatsmeow is written here, no code copied.

**Why** A message that vanishes is worse than one that is only named. The vendored tree has diverged (its Signal layer is ours), so a full sync would undo local work, while single fixes stay reviewable and keep their MIT attribution.

**Where** `apps/desktop/crates/rv-core/src/whatsapp.rs` `apps/mobile/modules/whatsapp/android/src/main/java/com/rocketvibe/whatsapp/WhatsAppNotifier.kt` `apps/mobile/modules/whatsapp/android/src/main/res/values-fr/strings.xml` `apps/mobile/modules/whatsapp/android/src/main/res/values/strings.xml` `apps/mobile/modules/whatsapp/ios/WhatsAppDelegate.swift` `crates/rv-whatsapp/engine/src/actions.rs` `crates/rv-whatsapp/engine/src/content.rs` `crates/rv-whatsapp/engine/src/export.rs` `crates/rv-whatsapp/engine/src/lib.rs` `crates/rv-whatsapp/engine/src/projection.rs` `crates/rv-whatsapp/engine/src/receive.rs` `crates/rv-whatsapp/src/client.rs` `crates/rv-whatsapp/src/client/lifecycle.rs` `crates/rv-whatsapp/src/client/node_io.rs` `crates/rv-whatsapp/src/client/offline_resume.rs` `crates/rv-whatsapp/src/client/sessions.rs` `crates/rv-whatsapp/src/features/groups.rs` `crates/rv-whatsapp/src/handlers/call.rs` `crates/rv-whatsapp/src/handlers/message.rs` `crates/rv-whatsapp/src/handlers/notification/groups.rs` `crates/rv-whatsapp/src/handshake.rs` `crates/rv-whatsapp/src/inbound_queue.rs` `crates/rv-whatsapp/src/keepalive.rs` `crates/rv-whatsapp/src/message/receive.rs` `crates/rv-whatsapp/src/message/special.rs` `crates/rv-whatsapp/src/retry.rs` `crates/rv-whatsapp/wacore/binary/src/decoder.rs` `crates/rv-whatsapp/wacore/binary/src/stream.rs` `crates/rv-whatsapp/wacore/noise/src/framing.rs` `crates/rv-whatsapp/wacore/src/handshake/runner.rs` `crates/rv-whatsapp/wacore/src/socket/noise_socket.rs` `crates/rv-whatsapp/wacore/src/stanza/call.rs` `crates/rv-whatsapp/wacore/src/stanza/group_call.rs` `crates/rv-whatsapp/wacore/src/types/call.rs` `crates/rv-whatsapp/wacore/src/voip/engine.rs` `crates/rv-whatsapp/wacore/src/voip/rtp.rs` `crates/rv-whatsapp/wacore/src/voip/session.rs` `packages/provider-whatsapp/src/projection.ts` `apps/desktop/crates/rv-core/src/i18n.rs` `apps/mobile/ui/messages.ts`

**Tests** `crates/rv-whatsapp/engine/src/receive_tests.rs` `crates/rv-whatsapp/src/bench_support.rs` `crates/rv-whatsapp/src/client/tests.rs` `crates/rv-whatsapp/src/handlers/call/identity_tests.rs` `crates/rv-whatsapp/src/handlers/notification/durability_tests.rs` `crates/rv-whatsapp/src/keepalive/tcp_e2e_tests.rs` `crates/rv-whatsapp/src/message/tests.rs` `crates/rv-whatsapp/tests/handshake_integration.rs` `crates/rv-whatsapp/wacore/binary/tests/packed_equivalence.rs` `packages/provider-whatsapp/src/projection.test.ts`

**Evidence** Each port has a regression test that fails without it. Not proven against a phone: how often the server sends packed character 12, whether it already filters forged deletions, and the `e` attribute of offers held during a short disconnect.

**Revisit** If the vendored tree is brought to a newer upstream as a whole, or a live call shows offers without `e`.
