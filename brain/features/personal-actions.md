# Personal message actions

Open **Settings > Message actions** for the current account and choose a target
language code such as `th`. Translation starts off. **Translate** in a message
menu keeps the original in place. The result below it shows the detected and
target languages and provider. Copy, hide or change the language for this message.
A failure offers a manual retry. Nothing is posted to the room.

## Providers and privacy

- LibreTranslate takes an HTTPS base URL and an optional API key.
- Google Cloud Translation v2 uses an API key.
- An OpenAI-compatible chat completions service takes its HTTPS base URL
  (including a version path if required), model and optional key. The model
  must return JSON with `source` and `text`.
- Google Translate without a key is manual only and requires the
  [experimental unlock](experimental-integrations.md#unlock). It posts form
  data to an undocumented interface. Google may restrict or change it. The
  unlock is a local preference and grants no permission from Google.

The provider receives message text and the target language directly from the
client. Treat the whole text as shared. Code spans, URLs, mentions and common
markup are replaced with numbered placeholders for fidelity, without any
guarantee of anonymisation. Missing or reordered placeholders fail the request.
The client sends no chat credentials or room IDs. It never falls back to another
service. Rooms flagged encrypted and protected message payloads are excluded.
WhatsApp text is already decrypted on the device, so translation can share it
outside WhatsApp. Browser providers must permit cross-origin requests.

## Room rules

After translating, choose **Always translate here** and confirm. The selected
provider must see visible message text to detect its language, even for messages
that do not match. Only matching results appear. There is one source language
per room. Stopping is available inline, in room information where supported,
and in settings. Changing providers, credentials, endpoint or model clears rules.
There is no background history job or general scripting engine.

## Implementation

Android and iOS share the Expo screens and SecureStore. Mobile and web use
`packages/message-actions/src/translation.ts`, with visibility from FlashList
and IntersectionObserver respectively. Web settings and rules last only for
this signed-in session. GTK and macOS SwiftUI use `rv-core/src/translation.rs`
and the system keyring, via `rv-gtk/src/translation.rs` or `rv-ffi` and
`TranslationModel.swift`. Results stay in bounded memory, scoped to the
account, room, message and original text. Saving provider settings clears them.

## Sources

- [`packages/message-actions/src/labels.ts`](../../packages/message-actions/src/labels.ts)
- [`packages/message-actions/src/translation.ts`](../../packages/message-actions/src/translation.ts)
- [`apps/mobile/ui/translations.tsx`](../../apps/mobile/ui/translations.tsx)
- [`apps/mobile/ui/personalActions.ts`](../../apps/mobile/ui/personalActions.ts)
- [`apps/web/src/translations.tsx`](../../apps/web/src/translations.tsx)
- [`apps/desktop/crates/rv-core/src/translation.rs`](../../apps/desktop/crates/rv-core/src/translation.rs)
- [`apps/desktop/crates/rv-ffi/src/translation.rs`](../../apps/desktop/crates/rv-ffi/src/translation.rs)
- [`apps/desktop/crates/rv-gtk/src/translation.rs`](../../apps/desktop/crates/rv-gtk/src/translation.rs)
- [`apps/desktop/macos/Sources/RocketVibe/Translations.swift`](../../apps/desktop/macos/Sources/RocketVibe/Translations.swift)
- [`apps/desktop/macos/Sources/RocketVibeKit/TranslationModel.swift`](../../apps/desktop/macos/Sources/RocketVibeKit/TranslationModel.swift)
- [`apps/web/src/experimental.ts`](../../apps/web/src/experimental.ts)
- [`apps/web/src/ui/login.tsx`](../../apps/web/src/ui/login.tsx)
- [`apps/web/tests/translations.mjs`](../../apps/web/tests/translations.mjs)
- [`apps/mobile/lib/translation.test.ts`](../../apps/mobile/lib/translation.test.ts)
