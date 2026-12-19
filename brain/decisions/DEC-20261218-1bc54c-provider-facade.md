# DEC-20261218-1bc54c Every server protocol goes through a provider facade

**Kind** ADR

**Status** active

**Who** unknown, implemented in fb194c935.

**When** 2026-07-13

**What** Everything that names a server endpoint or stream goes through the `Provider` contract, so the screens and stores stay protocol-neutral; the façade was built for Rocket.Chat alone and now carries Rocket.Chat, Mattermost/kChat, Vibez, Slack, Teams and WhatsApp drivers.

**Why** A second backend (Mattermost/kChat) was expected and screens written against one server's API would have had to be rewritten.

**Where** `packages/provider-api/src/provider.ts#Provider`; `apps/mobile/providers/index.ts#createProvider`; `apps/desktop/crates/rv-core/src/provider.rs`. `apps/desktop/crates/rv-gtk/src/chat_native.rs` `apps/desktop/crates/rv-gtk/src/details/native_rooms.rs` `apps/desktop/crates/rv-gtk/src/details/native_favorites.rs` `apps/desktop/crates/rv-ffi/src/native_files.rs` `apps/desktop/crates/rv-ffi/src/native_emojis.rs` `apps/desktop/crates/rv-ffi/src/native_profiles.rs` `apps/desktop/crates/rv-ffi/src/native_rooms.rs` `apps/desktop/crates/rv-gtk/src/settings/native_profiles.rs`; `apps/mobile/providers/rocketchat/index.ts#createRcProvider`; `apps/mobile/providers/rocketchat/history.ts`; `apps/mobile/providers/mattermost/index.ts`; `apps/mobile/providers/mattermost/history.ts`; `apps/mobile/providers/vibez/index.ts` `apps/mobile/lib/sessionTransport.ts#clientForSession` `apps/mobile/lib/providerProfiles.ts#mountProviderProfiles` `apps/mobile/lib/providerEmojis.ts#mountProviderEmojis` `apps/mobile/lib/providerError.ts#describeProviderError`; `apps/desktop/macos/Sources/RocketVibe/NativeFavoriteControls.swift`; `apps/desktop/macos/Sources/RocketVibe/NativeRoomControls.swift`; `apps/desktop/macos/Sources/RocketVibeKit/ChatProvider.swift`

**Tests** `packages/provider-api/src/provider.test.ts`. `apps/desktop/crates/rv-gtk/src/tests/native_navigation.rs` `apps/desktop/crates/rv-gtk/src/tests/link_previews.rs` `apps/desktop/crates/rv-gtk/src/tests/login_layout.rs` `apps/desktop/crates/rv-gtk/src/smoke/native_files.rs` `apps/desktop/crates/rv-gtk/src/smoke/native_reads.rs` `apps/desktop/crates/rv-gtk/src/smoke/native_reload.rs` `apps/desktop/crates/rv-gtk/src/smoke/room_management.rs` `apps/mobile/providers/vibez/index.test.ts` `apps/mobile/lib/providerError.test.ts` `packages/provider-api/src/testing.ts`

**Evidence** Moved from brain/decisions.md, section 'Product scope'. The legacy entry said only `rocketchat` existed; the code now has several providers.

**Revisit** If a provider needs a flow the contract cannot express without leaking its protocol.

**Alternatives** Calling Rocket.Chat directly from screens and stores.

**Consequences** A new server type is a new driver plus translator; capability flags decide what screens show.
