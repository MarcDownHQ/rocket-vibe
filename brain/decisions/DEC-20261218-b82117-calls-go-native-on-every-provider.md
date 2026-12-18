# DEC-20261218-b82117 Calls go native on every provider

**Kind** ADR

**Status** active

**Who** The maintainer decided calls are carried natively and research comes first (2026-11-02). Implementing agents chose the adapter order.

**When** 2026-11-02

**What** Calls on Teams, Rocket.Chat (Jitsi), kChat (kMeet) and Slack (huddles) are carried by the apps themselves with no web page, WebView or browser: one `rv-call` crate with a signalling adapter per protocol over the libwebrtc both apps already ship through LiveKit, built in the order Jitsi, Chime, Teams 1:1 audio, Teams meetings and video; each provider's call window stays as the fallback until its adapter is proven.

**Why** A call window on the provider's web page asks Teams users for a Microsoft sign-in the app cannot spare them (the FOCI exchange is refused) and keeps every provider's media outside the app's audio chain.

**Where** `crates/rv-call/src/**` `crates/rv-call/Cargo.toml` `crates/rv-call/Cargo.lock` `crates/rv-call/rustfmt.toml` `crates/rv-call/examples/jitsi-join.rs` `apps/desktop/voice/src/call.rs` `crates/rv-voice-mobile/src/call.rs` `apps/desktop/crates/rv-ffi/src/jitsi_call.rs` `apps/desktop/crates/rv-gtk/src/native_call.rs` `apps/desktop/crates/rv-gtk/src/call_chat.rs` `apps/desktop/crates/rv-core/src/mattermost/calls.rs` `apps/mobile/providers/mattermost/pluginCalls.ts#PLUGIN_CALL` `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift` `packages/provider-api/src/calls.ts`

**Tests** `.github/workflows/providers.yml` `.github/workflows/desktop-voice.yml` `apps/mobile/providers/mattermost/pluginCalls.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Calls go native on every provider, research first (2026-11-02)'. Research recorded in brain/architecture/native-calls.md.

**Revisit** When an adapter is proven, retire that provider's call window; if a provider ships an official calling SDK usable by third parties.

**Alternatives** Keep each provider's web call page in a window; embed a WebView.

**Consequences** Each provider's unofficial signalling is ours to maintain; the web call windows survive as fallbacks until replaced.
