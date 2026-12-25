# DEC-20261220-f38aa9 Personal message translation

**Kind** ADR

**Status** superseded

**Who** The maintainer chose personal actions, inline translation, optional room automation and an experimental unlock for unofficial Google Translate. The implementation uses account-local settings, manual-only experimental translation and a memory-only web session.

**When** 2026-12-20

**What** Start with a translation action on ordinary message text. Keep the original and display results locally. After a successful manual translation a separate confirmation enables a source language rule for visible messages in that room. Exclude rooms flagged encrypted. The experimental provider requires the device unlock even at dispatch.

**Why** Direct provider requests allow personal use across chat services without giving a chat server translation keys or posting a translation to others. Limiting the undocumented interface to deliberate single requests reduces unintended disclosure.

**Where** `apps/desktop/crates/rv-gtk/Cargo.toml`, `docs/protocol/rocketchat-inventory.json`, `docs/protocol/rocketchat-inventory.md`, `apps/desktop/crates/rv-gtk/src/message_list.rs`, `apps/desktop/Cargo.lock`, `apps/desktop/crates/rv-core/Cargo.toml`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/src/lib.rs`, `apps/desktop/crates/rv-core/src/translation.rs`, `apps/desktop/crates/rv-ffi/src/accounts.rs`, `apps/desktop/crates/rv-ffi/src/lib.rs`, `apps/desktop/crates/rv-ffi/src/translation.rs`, `apps/desktop/crates/rv-ffi/src/whatsapp.rs`, `apps/desktop/crates/rv-gtk/src/actions_menu.rs`, `apps/desktop/crates/rv-gtk/src/chat_native.rs`, `apps/desktop/crates/rv-gtk/src/chat_whatsapp.rs`, `apps/desktop/crates/rv-gtk/src/details.rs`, `apps/desktop/crates/rv-gtk/src/main.rs`, `apps/desktop/crates/rv-gtk/src/rows.rs`, `apps/desktop/crates/rv-desktop/src/secrets.rs`, `apps/desktop/crates/rv-gtk/src/settings.rs`, `apps/desktop/crates/rv-gtk/src/translation.rs`, `apps/desktop/crates/rv-gtk/src/window.rs`, `apps/desktop/macos/Sources/RocketVibe/Details.swift`, `apps/desktop/macos/Sources/RocketVibe/RoomView.swift`, `apps/desktop/macos/Sources/RocketVibe/SettingsView.swift`, `apps/desktop/macos/Sources/RocketVibe/Translations.swift`, `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`, `apps/desktop/macos/Sources/RocketVibeKit/Settings.swift`, `apps/desktop/macos/Sources/RocketVibeKit/TranslationModel.swift`, `apps/mobile/app/message-actions.tsx`, `apps/mobile/app/room-info.tsx`, `apps/mobile/app/room/[rid].tsx`, `apps/mobile/app/settings/index.tsx`, `apps/mobile/app/settings/message-actions.tsx`, `apps/mobile/app/thread/[id].tsx`, `apps/mobile/ui/experimentalProviders.ts`, `apps/mobile/ui/messages.ts`, `apps/mobile/ui/personalActions.ts`, `apps/mobile/ui/session.tsx`, `apps/mobile/ui/translations.tsx`, `apps/web/dist/**`, `apps/web/src/app.ts`, `apps/web/src/conversation-parity.css`, `apps/web/src/experimental.ts`, `apps/web/src/native-strings.generated.json`, `apps/web/src/panels.ts`, `apps/web/src/translations.tsx`, `apps/web/src/ui/login.tsx`, `apps/web/src/ui/messages.tsx`, `brain/impact.json`, `packages/message-actions/src/labels.ts`, `packages/message-actions/src/translation.ts`.

**Tests** `apps/web/tests/app-lifecycle.test.ts`, `apps/desktop/macos/Tests/RocketVibeKitTests/SettingsTests.swift`, `apps/mobile/lib/translation.test.ts`, `apps/web/tests/translations.mjs`, `apps/desktop/crates/rv-core/src/translation.rs#experimental_is_manual_only_and_requires_unlock`.

**Evidence** [Message actions](../features/message-actions.md) and [the existing unlock](../features/experimental-integrations.md#unlock) supply the UI entry points. Google's [API terms](https://developers.google.com/terms) specify documented access. The unofficial option is unsupported and may be restricted or withdrawn.

**Revisit** When the provider interface changes, when encrypted content needs a local-only provider, or when another personal action needs a shared registration mechanism.

**Alternatives** Opening a translation website interrupts reading. A server proxy would handle every credential and message. A general script runtime would introduce unnecessary permissions for a single action.

**Consequences** Provider setup is per account. Native credentials live in secure storage. Browser settings expire on reload. Automatic language detection shares visible text including nonmatching languages. No provider fallback or background history scan.
