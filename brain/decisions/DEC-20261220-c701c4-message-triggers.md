# DEC-20261220-c701c4 Personal message actions and room triggers

**Kind** ADR

**Status** active

**Supersedes** DEC-20261220-f38aa9

**Who** The maintainer chose automatic Google Translate behind the experimental unlock and personal actions with room triggers. The implementation defaults to a literal local text filter, two request formats and private inline output.

**When** 2026-12-20

**What** Keep the account-local Translate action and its confirmed language rules. Apply those rules to the unofficial provider while unlocked. Allow named HTTPS JSON and OpenAI-compatible prompt actions. Enable a separate room trigger from a successful result, with an optional case-insensitive substring. Keep encrypted rooms and protected payloads excluded.

**Why** Each client can use the same services without a chat server proxy or chat write permissions. A separate opt-in for each room makes automatic sharing explicit. A local filter can limit custom requests before any text is shared.

**Where** `apps/desktop/crates/rv-gtk/Cargo.toml`, `docs/protocol/rocketchat-inventory.json`, `docs/protocol/rocketchat-inventory.md`, `apps/desktop/crates/rv-gtk/src/message_list.rs`, `apps/desktop/Cargo.lock`, `apps/desktop/crates/rv-core/Cargo.toml`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/src/lib.rs`, `apps/desktop/crates/rv-core/src/translation.rs`, `apps/desktop/crates/rv-ffi/src/accounts.rs`, `apps/desktop/crates/rv-ffi/src/lib.rs`, `apps/desktop/crates/rv-ffi/src/translation.rs`, `apps/desktop/crates/rv-ffi/src/whatsapp.rs`, `apps/desktop/crates/rv-gtk/src/actions_menu.rs`, `apps/desktop/crates/rv-gtk/src/chat_native.rs`, `apps/desktop/crates/rv-gtk/src/chat_whatsapp.rs`, `apps/desktop/crates/rv-gtk/src/details.rs`, `apps/desktop/crates/rv-gtk/src/main.rs`, `apps/desktop/crates/rv-gtk/src/rows.rs`, `apps/desktop/crates/rv-desktop/src/secrets.rs`, `apps/desktop/crates/rv-gtk/src/settings.rs`, `apps/desktop/crates/rv-gtk/src/translation.rs`, `apps/desktop/crates/rv-gtk/src/window.rs`, `apps/desktop/macos/Sources/RocketVibe/Details.swift`, `apps/desktop/macos/Sources/RocketVibe/RoomView.swift`, `apps/desktop/macos/Sources/RocketVibe/SettingsView.swift`, `apps/desktop/macos/Sources/RocketVibe/Translations.swift`, `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`, `apps/desktop/macos/Sources/RocketVibeKit/Settings.swift`, `apps/desktop/macos/Sources/RocketVibeKit/TranslationModel.swift`, `apps/mobile/app/message-actions.tsx`, `apps/mobile/app/room-info.tsx`, `apps/mobile/app/room/[rid].tsx`, `apps/mobile/app/settings/index.tsx`, `apps/mobile/app/settings/message-actions.tsx`, `apps/mobile/app/thread/[id].tsx`, `apps/mobile/ui/experimentalProviders.ts`, `apps/mobile/ui/messages.ts`, `apps/mobile/ui/personalActions.ts`, `apps/mobile/ui/session.tsx`, `apps/mobile/ui/translations.tsx`, `apps/web/dist/**`, `apps/web/src/app.ts`, `apps/web/src/conversation-parity.css`, `apps/web/src/experimental.ts`, `apps/web/src/native-strings.generated.json`, `apps/web/src/panels.ts`, `apps/web/src/translations.tsx`, `apps/web/src/ui/login.tsx`, `apps/web/src/ui/messages.tsx`, `brain/impact.json`, `packages/message-actions/src/labels.ts`, `packages/message-actions/src/translation.ts`.

**Tests** `apps/web/tests/app-lifecycle.test.ts`, `apps/desktop/macos/Tests/RocketVibeKitTests/SettingsTests.swift`, `apps/mobile/lib/translation.test.ts`, `apps/web/tests/translations.mjs`, `apps/desktop/crates/rv-core/src/translation.rs#experimental_rules_require_unlock`.

**Evidence** [Personal actions](../features/personal-actions.md) describes the two formats and [experimental integrations](../features/experimental-integrations.md) describes the existing unlock. Google Translate without a key uses an unofficial interface which may change or be restricted.

**Revisit** When another service needs different input or output, or when local language detection becomes available.

**Alternatives** Scripts would require a permissions model and runtime. A shared server workflow would expose private provider credentials and message results beyond the client.

**Consequences** Language detection shares all eligible visible text with the selected provider. Custom actions send the full text of matching messages. Native clients use secure storage. Web settings last for the signed-in session. Results are transient and requests may repeat.
