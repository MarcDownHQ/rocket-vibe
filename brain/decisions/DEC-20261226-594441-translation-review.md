# DEC-20261226-594441 Review translations before using them in a draft

**Kind** Rule

**Status** active

**Who** The maintainer asked for distinct settings icons, legible provider names, a stable checkmark on the chosen provider, native settings buttons, unobtrusive translations, immediate stopping and a round trip before sending. The agent chose the chat bubble, the initial target and how to confirm a translation.

**When** 2026-12-26

**What** In the GTK provider picker, mark the chosen provider while the pointer or keyboard highlights other options. Keep the original and the translated text visible, with controls on demand. Stop auto-translation immediately. Keep confirmation when enabling it because it shares new text with the provider. Offer an explicit draft preview using the configured provider, initially targeting the source of the room rule when available. Show the original, translation and reverse translation. Require confirmation to replace the draft, leaving sending to the composer.

**Why** A checkmark that follows the pointer makes it look like the service receiving message text has changed. Repeating settings below messages obscures the conversation. A writer needs to check meaning before sharing a translation, without risking a silent send or losing the original on cancellation.

**Where** `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/src/translation.rs`, `apps/desktop/crates/rv-gpui/src/composer.rs`, `apps/desktop/crates/rv-gpui/src/composer_view.rs`, `apps/desktop/crates/rv-gpui/src/format.rs`, `apps/desktop/crates/rv-gpui/src/translation.rs`, `apps/desktop/crates/rv-gpui/src/translation/draft.rs`, `apps/desktop/crates/rv-gtk/src/composer.rs`, `apps/desktop/crates/rv-gtk/src/settings.rs`, `apps/desktop/crates/rv-gtk/src/translation.rs`, `apps/desktop/crates/rv-gtk/src/translation/draft.rs`, `apps/desktop/macos/Sources/RocketVibe/Composer.swift`, `apps/desktop/macos/Sources/RocketVibe/Translations.swift`, `apps/desktop/macos/Sources/RocketVibeKit/RoomModel.swift`, `apps/desktop/macos/Sources/RocketVibeKit/TranslationModel.swift`, `apps/mobile/app/settings/index.tsx`, `apps/mobile/ui/composer.tsx`, `apps/mobile/ui/translations.tsx`, `apps/web/src/conversation-parity.css`, `apps/web/src/panels.ts`, `apps/web/src/settings-parity.css`, `apps/web/src/translations.tsx`, `apps/web/src/ui/format.tsx`, `docs/protocol/rocketchat-inventory.json`, `packages/message-actions/src/labels.ts`, `packages/message-actions/src/translation.ts`, `apps/web/dist/**`.

**Tests** `apps/mobile/lib/translation.test.ts`, `apps/web/tests/translations.mjs`, `apps/desktop/crates/rv-gtk/src/translation/draft.rs`, `apps/desktop/crates/rv-gtk/src/settings.rs`, `apps/desktop/crates/rv-core/src/translation.rs`.

**Evidence** [Personal message actions](../features/personal-actions.md) describes provider access, private results and per-room rules.

**Revisit** When providers support local translation or choosing a source explicitly.
