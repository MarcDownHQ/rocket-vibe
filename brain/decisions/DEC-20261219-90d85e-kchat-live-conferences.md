# DEC-20261219-90d85e kChat room events, workspace access and conference cleanup

**Kind** Rule

**Status** active

**Who** The maintainer requested the upstream discrepancies be resolved. The implementing agent chose the protocol checks and fallbacks.

**When** 2026-12-19

**What** Subscribe to the open room for typing. Match conference events by channel and meeting and distinguish local cancellation, departure and remote closure. Treat an active scheduled absence as Away unless Do Not Disturb applies. A workspace lock or a specific autologin denial preserves the account.

**Why** The account channels omit typing. A peer can leave a group call while others remain. An access restriction can affect only one workspace associated with a token.

**Where** `apps/desktop/crates/rv-core/src/mattermost/actions.rs` `apps/desktop/crates/rv-core/src/mattermost/kchat.rs` `apps/desktop/crates/rv-core/src/mattermost/mod.rs` `apps/desktop/crates/rv-core/src/mattermost/pusher.rs` `apps/desktop/crates/rv-core/src/mattermost/socket.rs` `apps/desktop/crates/rv-core/src/mattermost/sync.rs` `apps/desktop/crates/rv-core/src/session.rs` `apps/desktop/crates/rv-ffi/src/lib.rs` `apps/desktop/crates/rv-gtk/src/chat.rs` `apps/desktop/macos/Sources/RocketVibe/CallWindow.swift` `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift` `apps/mobile/app/call/[callId].tsx` `apps/mobile/app/login.tsx` `apps/mobile/lib/call.ts` `apps/mobile/providers/mattermost/auth.ts` `apps/mobile/providers/mattermost/client.ts` `apps/mobile/providers/mattermost/index.ts` `apps/mobile/providers/mattermost/kmeet.ts` `apps/mobile/providers/mattermost/live.ts` `apps/mobile/providers/mattermost/pusher.ts` `apps/mobile/ui/messages.ts` `crates/rv-provider/src/rest.rs` `docs/protocol/rocketchat-inventory.json` `docs/protocol/rocketchat-inventory.md` `packages/provider-api/src/calls.ts`

**Tests** `apps/desktop/crates/rv-core/src/mattermost/kchat.rs` `apps/desktop/crates/rv-core/src/mattermost/mod.rs` `apps/mobile/providers/mattermost/kchat.test.ts` `apps/mobile/providers/mattermost/live.test.ts`

**Evidence** Clean-room comparison with Infomaniak/webapp-kChat at 1684e5fc and Infomaniak/mobile-kchat at 99f2c88f. The Pusher and HTTP tests use synthetic events.

**Revisit** Verify live event ordering and cancellation on a multi-device account. GTK cannot observe the close of an external browser fallback.
