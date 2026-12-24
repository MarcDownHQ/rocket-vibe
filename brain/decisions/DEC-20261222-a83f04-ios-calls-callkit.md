# DEC-20261222-a83f04 Vibez calls ring iPhones through APNs and CallKit

**Kind** Rule

**Status** active

**Who** The maintainer chose Vibez calls first, sent by the server straight to Apple with an APNs key; Rocket.Chat calls keep their notification. The design below is an agent default.

**When** 2026-12-22

**What** An iOS device adds its PushKit token to its push registration. With `VIBEZ_APNS_CONFIG_FILE`, the server sends a ring for that device to APNs as a VoIP push, and everything else through FCM. A token Apple refuses is forgotten and the same ring goes to FCM on its next attempt. The push holds identifiers only: the app reports the call at once under a neutral name, then reads the ring from the stored server.

**Why** FCM cannot send VoIP pushes, and only those wake a closed app to ring. iOS ends an app that takes one without reporting a call, so checking the ring first is not possible, and the ring's end cannot travel that way: the app polls the ring instead. The token has its own route because the registration's body is strict, so an older server answers 404 and nothing else changes.

**Where** `apps/server/src/apns.rs`; `apps/server/src/push.rs`; `apps/server/src/push/tests.rs`; `apps/server/tests/admin.rs`; `apps/server/src/http.rs`; `apps/server/src/lib.rs`; `apps/server/src/main.rs`; `apps/server/Cargo.toml`; `Cargo.lock`; `apps/server/migrations/0074_voip_tokens.sql`; `crates/rv-protocol/src/push.rs`; `crates/rv-protocol/src/lib.rs`; `docs/protocol/v1.schema.json`; `docs/protocol/v1.fixture.json`; `apps/web/src/crypto/**`; `apps/web/dist/**`; `docs/protocol/rocketchat-inventory.json`; `apps/mobile/providers/vibez/**`; `apps/mobile/modules/notification-reply/**`; `apps/mobile/modules/voice/**`; `apps/mobile/plugins/ios-scene.swift`; `apps/mobile/plugins/with-ios-scene.test.mjs`; `apps/mobile/app/voice-ring/**`; `apps/mobile/ui/voice.tsx`; `apps/mobile/ui/sync.tsx`; `apps/mobile/app.json`.

**Tests** `apps/server/src/push/tests.rs`; `apps/server/src/apns.rs`; `apps/mobile/providers/vibez/push.test.ts`; `apps/mobile/plugins/with-ios-scene.test.mjs`.

**Evidence** The server's requests are checked against a local stand-in for APNs. Nothing has been sent to Apple or rung a real iPhone yet.

**Revisit** After the first ring on a device, and when Rocket.Chat calls are wanted on the call screen: its servers would need the same direct path.
