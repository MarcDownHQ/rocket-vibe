# Personal message actions

Open **Settings > Message actions** for the current account and choose a target
language code such as `th`. Translation starts off. **Translate** in a message
menu keeps the original in place. Open the controls beside the translation
to copy it, hide it or change the target for that message. GPUI and GTK show a spinner
while waiting for a translation, including during draft review. A failure
offers a manual retry. Nothing is posted to the room.

## Translate before sending

Type a draft and choose **Translate** in the [composer](composer.md) tools
(on mobile, open **Aa**). The initial target is the source language of the
room rule if there is one, otherwise the account target. Check the language
code and choose **Translate**. The selected provider receives the draft,
then receives the translated text to translate back to the detected source.
Compare all three texts. A reverse translation can reveal a mistake, but
cannot guarantee accuracy.

**Use translation** replaces the text in the composer. Review or edit it
before pressing Send. Cancelling leaves the draft alone. If the source is
unknown, the target matches the source or either request fails, the preview
cannot be applied. Automatic room rules never submit drafts.

## Providers and privacy

- LibreTranslate takes an HTTPS base URL and an optional API key.
- Google Cloud Translation v2 uses an API key.
- An OpenAI-compatible chat completions service takes its HTTPS base URL
  (including a version path if required), model and optional key. The model
  must return JSON with `source` and `text`.
- Google Translate without a key requires the
  [experimental unlock](experimental-integrations.md#unlock). It posts form
  data to an undocumented interface. Mobile and desktop use the `MkEWBc` RPC
  at `translate.google.com/_/TranslateWebserverUi/data/batchexecute`, one
  translation per request. Web keeps `translate.googleapis.com/translate_a/single`
  because the batch response did not allow cross-origin reads in the
  2027-01-01 probe. Google may restrict or change either endpoint. The
  unlock is a local preference and grants no permission from Google.

The provider receives message text and the target language directly from the
client. Treat the whole text as shared. Code spans, URLs, mentions and common
markup are replaced with numbered placeholders for fidelity, without any
guarantee of anonymisation. Missing or reordered placeholders fail the request.
The client sends no chat credentials or room IDs. It never falls back to another
service. Rooms flagged encrypted and protected message payloads are excluded.
WhatsApp text is already decrypted on the device, so translation can share it
outside WhatsApp. Browser providers must permit cross-origin requests.

## Custom actions

In **Settings > Message actions > Custom actions**, enter a unique name and
choose a service (on the web, the AI prompt switch; off means an HTTP request).
Add the action, then select its name from a message menu.
Translation can stay off. The result appears under the message with Copy and
Hide. Multiple results can coexist. Delete an action to remove its room
triggers and results. Add it again to change its configuration.

- **HTTP request** posts JSON to the exact HTTPS URL. An example request
  is `{"text":"Fix #42","instruction":"Look up the issue"}`. Leave the
  instruction blank to send just `text`. Return JSON such as
  `{"text":"Issue 42 is closed"}`. Use a service that is safe to call again.
- **AI prompt** appends `/chat/completions` to an OpenAI-compatible HTTPS
  base URL. Supply a model and an instruction such as “Explain this error
  in two sentences”. The instruction is the system message. The selected
  text is the user message. The first assistant response appears as text.
- An optional API key goes in the Bearer header. Both services receive the
  complete message text, including code, links and mentions, without
  translation placeholders. The client adds no sender or conversation
  history. Choose a service you trust with this data.

## Room rules

Under a successful custom result, choose **Always run here**. Check the URL,
optionally enter **Text contains**, then confirm. The client matches a literal
substring without regard to case before sending anything. An empty filter
matches all eligible visible messages. Each action can have one trigger per
room. Stop it inline, in room information or in settings. Automatic requests
may repeat when the cache expires or after a restart.

In GPUI and GTK, open the conversation title, then choose **Auto-translation > Set up…**.
Check the source language, target and provider, then choose **Enable**. A recent
translation in the conversation can suggest a source. **Stop** removes the
rule immediately. For a direct conversation the controls are in the profile
opened from its header. WhatsApp group details also contain media and export.

Turn off **Show translations** to hide the results in just that conversation
until you turn it back on or restart the app. This pauses new automatic translation
requests. Requests already sent can finish. Turning it back on restores cached
results and checks visible messages again. A result you hid individually stays
hidden. Custom actions keep their own rules.

On the other clients, translate a message and confirm **Always translate here**.
The selected provider receives visible message text to detect its language,
including messages that do not match. Only matching results appear. Each room
has one source language. You can also stop a rule in account settings.
Changing providers, credentials, endpoint or model clears rules.
There is no background history job or general scripting engine.

## Implementation

Android and iOS share the Expo screens and SecureStore. Mobile and web use
`packages/message-actions/src/translation.ts`, with visibility from FlashList
and IntersectionObserver respectively. Web settings and rules last only for
this signed-in session. GTK and macOS SwiftUI use `rv-core/src/translation.rs`
and the system keyring, via `rv-gtk/src/translation.rs`
(`rv-gpui/src/translation.rs` in the [GPUI port](../architecture/desktop-gpui.md)) or `rv-ffi` and
`TranslationModel.swift`. Results stay in bounded memory, scoped to the
account, action, room, message and original text. Saving translation provider
settings clears translation results independently of custom results.

## Sources

- [GTK draft review](../../apps/desktop/crates/rv-gtk/src/translation/draft.rs)
- [GPUI draft review](../../apps/desktop/crates/rv-gpui/src/translation/draft.rs)
- [`packages/message-actions/src/labels.ts`](../../packages/message-actions/src/labels.ts)
- [`packages/message-actions/src/translation.ts`](../../packages/message-actions/src/translation.ts)
- [`apps/mobile/ui/translations.tsx`](../../apps/mobile/ui/translations.tsx)
- [`apps/mobile/ui/personalActions.ts`](../../apps/mobile/ui/personalActions.ts)
- [`apps/web/src/translations.tsx`](../../apps/web/src/translations.tsx)
- [`apps/desktop/crates/rv-core/src/translation.rs`](../../apps/desktop/crates/rv-core/src/translation.rs)
- [`apps/desktop/crates/rv-ffi/src/translation.rs`](../../apps/desktop/crates/rv-ffi/src/translation.rs)
- [`apps/desktop/crates/rv-gtk/src/translation.rs`](../../apps/desktop/crates/rv-gtk/src/translation.rs)
- [`apps/desktop/crates/rv-gpui/src/translation.rs`](../../apps/desktop/crates/rv-gpui/src/translation.rs)
- [`apps/desktop/macos/Sources/RocketVibe/Translations.swift`](../../apps/desktop/macos/Sources/RocketVibe/Translations.swift)
- [`apps/desktop/macos/Sources/RocketVibeKit/TranslationModel.swift`](../../apps/desktop/macos/Sources/RocketVibeKit/TranslationModel.swift)
- [`apps/web/src/experimental.ts`](../../apps/web/src/experimental.ts)
- [`apps/web/src/ui/login.tsx`](../../apps/web/src/ui/login.tsx)
- [`apps/web/tests/translations.mjs`](../../apps/web/tests/translations.mjs)
- [`apps/mobile/lib/translation.test.ts`](../../apps/mobile/lib/translation.test.ts)
