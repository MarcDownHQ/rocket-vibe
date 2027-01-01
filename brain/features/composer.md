# Composer

The field at the bottom of a room or thread: the text, its persisted draft, `@` / `:` / `/` completion, the reply (quote) banner, staged attachments and the voice button. A send goes through the optimistic text outbox, the file queue, or `commands.run` for a slash command. Mobile has one shared component (`ui/composer.tsx`); desktop uses `rv-gpui/src/composer.rs`, `rv-gtk/src/composer.rs` and `Composer.swift` (SwiftUI), all over `rv-core`.

The [draft translation preview](personal-actions.md#translate-before-sending) shows the original, the proposed translation and the translation back into the original language. Confirming replaces only the draft text. The usual Send action is still required.

## What a send does

- **Text** goes to the outbox: a client-generated 24-hex `_id`, an optimistic row shown at once, the intent persisted, then `chat.sendMessage`. A replay never duplicates (the server dedups on `_id`). The full mechanism, including the 400-on-replay quirk confirmed by `chat.getMessage`, is in [offline and sync](offline-and-sync.md).
- **Staged files** go to the upload queue one by one, in order, and the typed text becomes the caption of the **first** file only (repeated on each, it would show as many times). See [uploads](uploads.md).
- **A draft that starts with `/name`** where `name` is a command the server lists goes to `commands.run`. See [slash commands](slash-commands.md).
- In an encrypted room the outbox encrypts when the message leaves, never before; a locked room shows an "unlock" composer on mobile (`LockedComposer`). See [E2EE](e2ee.md).
- A read-only room shows a note instead of the composer (mobile), or hides it (desktop). On Rocket.Chat every native app keeps the composer (the room's and a thread's on the desktop) when my global or room roles grant `post-readonly` (owners and moderators by default), whom the server lets post: mobile `apps/mobile/ui/postReadonly.ts` (asked when the room is read-only); desktop `Session::may_post_read_only` (from `Session::permissions`, read once per session), GTK `OpenRoom::locked` in `rv-gtk/src/chat.rs` (asked when the room opens, so a room made read-only while open keeps them), SwiftUI `RoomModel.writingLocked` (`RoomView`, `ThreadView`). Message actions, files dropped and "Also send to the room" follow the same rule.

Neither app **emits** the typing indicator: emitting needs a DDP method call, and the DDP client has no `call` by design (`lib/typing.ts`). Both only listen.

## Drafts

In GPUI, focusing the draft or the subject clears selected message text.
Selecting text in history collapses the draft selection at its caret.
Copy uses the visible conversation, including when a thread covers the room.

On Linux, a system picker such as Omarchy pastes with Shift+Insert. If a click in the history left the GPUI window itself focused, the visible room or thread composer takes focus and handles the paste at its saved selection. Other focused controls, dialogs and popovers keep their own shortcuts. A hidden composer cannot receive the paste.

Rocket.Chat drafts are kept per room (`rid`) and per thread (`rid:tmid`), written 400 ms after the last keystroke, removed when blank, and live in the per-server, per-account database, so they never leak between accounts.

- Mobile: table `drafts` (drafts; `db/schema.ts`), through the write queue of `DraftStore` so a debounced write that lands during a sync batch is not lost with that batch's transaction. `ui/drafts.ts` (`useDraft`) creates one debouncer per key (`ui/deferredDraft.ts`, tested with an injected clock) and **flushes on unmount or key change**, under the old key: the last characters typed before leaving are kept, and never written under the new room. The screen mounts the composer only once the draft is read, so it cannot overwrite it with an empty string. MMKV was considered and rejected: the debounce hides SQLite's latency and the extra native dependency was not worth it.
- Desktop: table `drafts` (`Store::draft`, `set_draft`). GTK's `Composer::bind` restores the draft and debounces with a generation counter; SwiftUI's `RoomModel.draft` uses a cancellable 400 ms task.
- After a file send, mobile clears the field only if it still holds the caption that left: text typed during a long upload is kept (`draftRef`).

In an encrypted Vibez room or thread, GPUI and GTK pass each edit to `Access::autosave_draft`. Each open conversation keeps one pending draft in memory. An edit replaces the pending text before its task starts. Once the writer has the conversation lock, it seals the latest text. An explicit save before sending supersedes pending edits and starts a new generation of saves. A queued writer from the previous generation cannot take text typed after Send. Closing the conversation drops any pending text. The ordinary SQL draft table never receives these drafts.

## A text too long for Rocket.Chat

Over the server's `Message_MaxAllowedSize`, a send can only fail, so nothing is sent: a dialog says how many characters the server takes and offers the text as `message.txt`, or asks to shorten it when `Message_AllowConvertLongMessagesToAttachment` or `FileUpload_Enabled` is off. The file leads what is staged, and the quote stays as its caption. Cancel, or a click outside, keeps the draft. Retry on a failed message over the limit makes the same offer; the row goes once the file is queued. The limit is read once per session with `UI_Use_Real_Name`; it does not apply in an encrypted room, where the server cannot read the text. Desktop: `rv-core/src/long_text.rs`, `attach::offer_file` in GTK, `longTextOverlay` in SwiftUI. Mobile: `lib/longText.ts` and `ui/longText.ts`. The `--mcp` host refuses such a text with an error. "Also send to the room" is lost when a thread reply goes as a file: uploads have no `tshow`.

## Replies (quotes)

A reply uses Rocket.Chat's native quote: the text is prefixed by an invisible link `[ ](<permalink>?msg=<id>)`. The server recognises it, attaches the quoted message (`message_link`, `author_name`, `text`) and skips its link preview, so quotes interoperate with the official clients.

- The permalink is built on the server's `Site_Url`, falling back on the base URL (mobile `messagePermalink` in `lib/quote.ts`, desktop `Session::permalink` / `actions::permalink`), with the canonical path `/channel/<name>`, `/group/<name>` or `/direct/<rid>`. Built on the base URL alone it was not recognised whenever the two differed (proxy alias, emulator `10.0.2.2`), and the quote vanished once the server echo replaced the optimistic attachments.
- Mobile: the action sheet arms a target in a module store (`ui/reply.ts`) keyed `rid` or `rid:threadId`, so a room and a thread stacked on it never steal each other's target. The composer shows it in `ReplyBanner` with a thumbnail of the quoted image, focuses the field, and on send prefixes the text (`quote`) and shows an optimistic quote card (`localQuoteAttachment`, nested at most 2 levels) until the server version arrives. The target is consumed by the send, cancelled by the cross or the Android back button, and cleared at session end (`forgetReplies`): the permalink embeds the old server's URL. A reply is not offered in an encrypted room (the server cannot read the text it would build the card from); one answers in a thread there.
- Mobile swipe: dragging a timeline row to the right past 64 px (`ui/swipeToReply.tsx`, a gesture-handler pan that fails on a vertical move so the list keeps scrolling) arms the same target without the sheet. `useQuickReply` / `quickReply` (`ui/quickReply.ts`) apply the sheet's Reply rules (no system event, read-only room, encrypted room outside Vibez, nor server without `quotes`, Rocket.Chat always) and build the target with the sheet's `permalinkTarget`, or Vibez's `quoteSelection`; a refusal plays a warning tick. Not offered on outbox rows nor in a protected (private Vibez) room, whose quote needs the sheet's crypto actor.
- Web: on a touch screen, the same swipe on a `.message` (`swipeToReply` in `apps/web/src/ui/messages.tsx`, pointer events with `touch-action: pan-y`) calls `swipeReply`, which runs the menu's `startQuote` when the server offers quotes; private conversations' rows do not carry it.
- GTK: `Composer::set_reply` shows a bar with the author and a preview; `submit` applies `actions::quote`.
- SwiftUI: "Reply" puts the quote link at the start of the draft (`RoomModel.quote`), with no separate bar.

## Mentions and emoji

`@` completion shows the room's recent authors at once, then, once typing pauses (300 ms on the native apps, 250 ms on the web), adds the people the server finds for the prefix: a member who never wrote, or a room whose list the local messages cannot answer, is offered all the same. Recent authors stay first; names match without regard to case or accents, on the username and on each word of the display name, which shows beside the username. The provider's whole-room mentions follow the people, or lead them on Teams as Teams' own composer does. The insertion is the provider's own text, which its send turns into its mention markup.

| Provider | Server search | Whole-room mentions | Inserted |
| --- | --- | --- | --- |
| Rocket.Chat | `rooms.membersOrderedByRole?filter=` in a channel or group, `spotlight` users elsewhere | `@all`, `@here` | `@username` (the server parses it) |
| Mattermost, kChat | `users/autocomplete?in_channel=&name=` (the channel's members, then `out_of_channel`), as their web composer asks | `@channel`, `@all`, `@here` | `@username` |
| Slack | the directory's people search (`spotlight`) | `@channel`, `@here` | `@username`, sent as `<@U…>` / `<!channel>` / `<!here>` |
| Teams | the room's roster (`/v1/threads/<rid>`, members named from their profiles), then the tenant's people search when few match | `Everyone` in group and meeting chats, first | `@<display name>`, sent as Teams' mention spans ([Teams](../architecture/teams.md)) |
| Vibez | `GET /api/v1/users?q=` (username prefix or display-name substring, 20 at most) | `@all`, `@here` | `@username` |

- Desktop (`rv-core/src/completion.rs`: `offered`, `rank`, `Specials`; `Session::mention_people`, `Session::special_mentions`): the last 30 authors (`Store::recent_authors`), myself excluded, 8 at most, in a popover driven by arrows, Enter, Tab and Escape. GTK (`Composer::bind_mentions`) asks the server after 300 ms and redraws the list when the answer still matches; SwiftUI asks rv-ffi's `mention_suggestions` after the same pause and keeps the highlighted row. In Vibez rooms both desktop clients use up to 50 distinct recent authors from `NativeStore::mention_authors`, then `NativeClient::search_users` after the pause. The directory fills missing display names. Deleted accounts are excluded. The whole-room choices come first.
- Mobile (`lib/mentionCompletion.ts`, `ui/mentionCompletion.tsx`; the providers' `searchMentions`, `mentionSpecials` and `mentionSpecialsFirst` in `provider-api`, `packages/provider-api/src/mentions.ts`, `packages/provider-teams/src/mentions.ts`): authors of the room's last 400 messages; a bare `@` shows all and asks the server only when the room has no author yet; answers are cached per query; ranking is exact, then prefix, then substring, a person before a special mention, ties by recency, and a person the server returned is kept even when only their email matched (except on Vibez, whose older servers ignore `q`); up to 12 in a horizontal band, a chip reading `@username · Name`. `@` only opens a token at a word start (not inside an email). A thread offers the whole room's authors.
- Web (`apps/web/src/mention-candidates.ts`, `app.ts`): the room's loaded authors at once, then `/api/v1/users?q=`; `@all` / `@here` first when they match; 8 rows.

Link previews of what one sends are the server's work on Rocket.Chat (`message.urls`), Mattermost and kChat (`metadata.embeds`), Slack (unfurled by Slack) and Vibez (its link preview jobs). Teams computes none for a received message: the sending client attaches it, so the Teams providers write Teams' own `properties.links` entry after the post ([Teams](../architecture/teams.md)).

`:` completion, custom emoji and the picker are in [emoji](emoji.md). The `@`, `:` and `/` bands are mutually exclusive.

## Editing

Editing is a message action, not a composer mode. Mobile edits in the action sheet's own text field ([message actions](message-actions.md)). GTK edits in place in the message list (`MessageList::start_edit`), and **Up in an empty composer** edits my last message when the server still allows it (else a "too late" toast). SwiftUI opens an edit card in a modal overlay on Up (`Composer.swift`) and edits in place from the menu.

## Formatting

GTK has a formatting toolbar (bold, italic, strike, heading, link (Ctrl+Shift+K, Ctrl+K being the [room switcher](room-switcher.md)), inline code, code block, quote, bullets, numbers) over `rv-core/src/compose.rs`, which toggles Rocket.Chat markers around the selection or before its lines. The draft is styled as typed (`compose::spans`), markers are hidden except on the cursor's line (`hidden_markers`), Shift+Enter in a list continues it (`list_break`), and misspelled words get suggestions and "Add to dictionary" on right-click (`rv-desktop/src/spell.rs`). Every desktop send and edit passes through `compose::fenced`, which puts code fences on lines of their own as the server's parser needs. SwiftUI uses AppKit's text view (system spell checker, Emoji & Symbols) with an Aa toolbar that uses rv-ffi's `format_message` to apply the shared markers to the selection.

Mobile has the toolbar without the live styling: "Aa" in the expanded composer shows a row of buttons (bold, italic, strike, link, inline code, code block, quote, bullets, numbers, in GTK's order) over `lib/formatting.ts`, a port of `toggle_wrap`, `toggle_lines`, `code_block` and `link` with their test cases; they act on the selection the composer now tracks whole (`selectionEnd`, `placeSelection` in `ui/emojiCompletion.tsx`) and select the result.

## Keys and layout

- GTK: Enter sends, Shift+Enter breaks the line, the field grows to 160 px then scrolls. It never shrinks below one line (`min_content_height` from the font's line height), and when the window gives it less than its text needs it scrolls to the cursor rather than to the top (`Composer::new`, `fit`); the "only you" note above it scrolls past 140 px, so a long bot card cannot squeeze the field away (the thread page has the least room).
- SwiftUI: Return sends, Shift+Return breaks the line, Cmd+Return on the send button; the field grows to 170 px.
- GPUI, GTK, SwiftUI and mobile put formatting, the editor and actions inside one outline. Send stays at the lower right. Desktop remembers the Aa toggle across launches. When formatting tools overflow, GPUI and GTK show a horizontal scrollbar, SwiftUI offers a menu and Android shows paging arrows alongside the swipeable tools. Mobile starts with one line, gives the field the full width when focused or populated and shows Aa in the action row. Send is disabled until there is text, a staged file or a native reply. Stop replaces Send during recording. Mobile's field is multiline (Enter breaks the line; in a list item the break continues the list, or ends it on an empty item: `lib/listBreak.ts`, a port of `compose::list_break` with its test cases, applied in `ui/composer.tsx`'s `changeDraft` when `typedBreak` sees exactly one break typed at the caret); the smiley swaps the keyboard for the emoji panel and becomes a keyboard while it is open.

## Attachments in the composer

On mobile, + opens a native sheet (`app/attach.tsx`). Each available action has an icon. Library, camera, video, clipboard and file sources share the list with GIFs, stickers and polls when available. Schedule appears for eligible drafts and remains available by holding Send. A divider separates Cancel. The sheet answers through `ui/attachmentSource.ts` while staying open and the composer closes it after the picker returns, because Android crashes durably when an activity launches while a view is being removed (`ui/launchPicker.ts`). Picked files become chips (`ui/stagedAttachments.tsx`): a thumbnail, a real player for voice, a Reduced / Original toggle for reducible media (reduction happens at send, not at pick). Android back removes the last chip; a removed chip deletes its cache copy. Leaving the room parks the chips in memory for that room and thread (`parkedAttachments`).

Desktop: the file chooser, drag-and-drop on the page and paste (files, or a picture saved as PNG) stage files as chips (`rv-gtk/src/staged.rs`) with a preview and an image quality choice; `Staged::switch` keeps each room's chips while another is open.

## Parity

Both apps: outbox send with retry, drafts per room and thread, `@`/`:` completion, picker, quote reply, attachments with captions and quality, voice, slash commands. All native composers have formatting controls. Mobile and SwiftUI lack live draft styling. Desktop only: spell check, Up-to-edit. List continuation: all three (SwiftUI on Shift+Return through rv-ffi's `list_break`). Video reduction: mobile and web (where the browser encodes H.264), not the desktop. All clients can replay a staged voice message before sending.

## Web

The native serving-origin client uses the GTK toolbar/draft styling with a real DOM editor and ordinary native-protocol room/thread outboxes. Prepared files have GTK's 40-pixel thumbnail, name/type/size, remove and inline sound replay. Image preview opens the full-size viewer without invented caption or per-image size controls. The Original-quality checkbox is parked per room, defaults to reduction and applies JPEG 1920/82 and, for videos, H.264 720p with a progress row and Cancel when the batch leaves (its label names videos when some are staged; a browser without an H.264 encoder is told its videos go out as they are); [uploads](uploads.md) describes its atomic queue handoff, ordering and first-file caption. The native recording bar supplies elapsed time, Cancel and stop-to-listen; [voice messages](voice-messages.md) describes capture and replay. Browser tests qualify these flows on actual files.

## Sources

- [`apps/mobile/ui/postReadonly.ts`](../../apps/mobile/ui/postReadonly.ts)
- [`apps/mobile/ui/icon.tsx`](../../apps/mobile/ui/icon.tsx)
- [`apps/mobile/ui/kit.tsx`](../../apps/mobile/ui/kit.tsx)
- [`apps/desktop/crates/rv-gtk/src/style.rs`](../../apps/desktop/crates/rv-gtk/src/style.rs)
- [`apps/web/src/app.ts`](../../apps/web/src/app.ts)
- [`apps/web/src/staged.ts`](../../apps/web/src/staged.ts)
- [`apps/web/src/uploads.ts`](../../apps/web/src/uploads.ts)
- [`apps/web/src/video-reduce.ts`](../../apps/web/src/video-reduce.ts)
- [`apps/web/tests/images.mjs`](../../apps/web/tests/images.mjs)
- [`apps/web/tests/video-reduce.mjs`](../../apps/web/tests/video-reduce.mjs)
- [`apps/web/tests/features.mjs`](../../apps/web/tests/features.mjs)

- [`apps/desktop/crates/rv-core/src/long_text.rs`](../../apps/desktop/crates/rv-core/src/long_text.rs)
- [`apps/desktop/crates/rv-core/tests/long_text.rs`](../../apps/desktop/crates/rv-core/tests/long_text.rs)
- [`apps/desktop/macos/Sources/RocketVibeKit/LongText.swift`](../../apps/desktop/macos/Sources/RocketVibeKit/LongText.swift)
- [`apps/mobile/lib/longText.ts`](../../apps/mobile/lib/longText.ts)
- [`apps/mobile/ui/longText.ts`](../../apps/mobile/ui/longText.ts)
- [`apps/mobile/ui/composer.tsx`](../../apps/mobile/ui/composer.tsx)
- [`apps/mobile/ui/drafts.ts`](../../apps/mobile/ui/drafts.ts)
- [`apps/mobile/ui/deferredDraft.ts`](../../apps/mobile/ui/deferredDraft.ts)
- [`apps/mobile/ui/reply.ts`](../../apps/mobile/ui/reply.ts)
- [`apps/mobile/ui/replyBanner.tsx`](../../apps/mobile/ui/replyBanner.tsx)
- [`apps/mobile/ui/quickReply.ts`](../../apps/mobile/ui/quickReply.ts)
- [`apps/mobile/ui/swipeToReply.tsx`](../../apps/mobile/ui/swipeToReply.tsx)
- [`apps/web/src/ui/messages.tsx`](../../apps/web/src/ui/messages.tsx)
- [`apps/mobile/lib/quote.ts`](../../apps/mobile/lib/quote.ts)
- [`apps/mobile/lib/mentionCompletion.ts`](../../apps/mobile/lib/mentionCompletion.ts)
- [`apps/mobile/ui/mentionCompletion.tsx`](../../apps/mobile/ui/mentionCompletion.tsx)
- [`packages/provider-api/src/mentions.ts`](../../packages/provider-api/src/mentions.ts)
- [`packages/provider-teams/src/mentions.ts`](../../packages/provider-teams/src/mentions.ts)
- [`apps/web/src/mention-candidates.ts`](../../apps/web/src/mention-candidates.ts)
- [`apps/desktop/crates/rv-core/src/mattermost/actions.rs`](../../apps/desktop/crates/rv-core/src/mattermost/actions.rs)
- [`apps/desktop/crates/rv-core/src/teams/sync.rs`](../../apps/desktop/crates/rv-core/src/teams/sync.rs)
- [`apps/desktop/crates/rv-ffi/src/writing.rs`](../../apps/desktop/crates/rv-ffi/src/writing.rs)
- [`crates/rv-teams/src/service.rs`](../../crates/rv-teams/src/service.rs)
- [`apps/mobile/lib/typing.ts`](../../apps/mobile/lib/typing.ts)
- [`apps/mobile/lib/outbox.ts`](../../apps/mobile/lib/outbox.ts)
- [`apps/mobile/ui/stagedAttachments.tsx`](../../apps/mobile/ui/stagedAttachments.tsx)
- [`apps/mobile/ui/attachmentPreview.tsx`](../../apps/mobile/ui/attachmentPreview.tsx)
- [`apps/mobile/ui/attachmentSource.ts`](../../apps/mobile/ui/attachmentSource.ts)
- [`apps/mobile/ui/launchPicker.ts`](../../apps/mobile/ui/launchPicker.ts)
- [`apps/mobile/app/attach.tsx`](../../apps/mobile/app/attach.tsx)
- [`apps/mobile/db/schema.ts`](../../apps/mobile/db/schema.ts)
- [GPUI composer](../../apps/desktop/crates/rv-gpui/src/composer.rs) and [private drafts](../../apps/desktop/crates/rv-gpui/src/composer_quotes.rs)
- [GPUI shortcuts](../../apps/desktop/crates/rv-gpui/src/keys.rs), [window focus](../../apps/desktop/crates/rv-gpui/src/window.rs) and [clipboard checks](../../apps/desktop/tests/ui/check_clipboard.py)
- [Encrypted conversation](../../apps/desktop/crates/rv-core/src/native/crypto/enrollment/rooms/messages.rs) and [draft and send tests](../../apps/desktop/crates/rv-core/tests/native_crypto/rooms.rs)
- [`apps/desktop/crates/rv-gtk/src/composer.rs`](../../apps/desktop/crates/rv-gtk/src/composer.rs)
- [`apps/desktop/crates/rv-gtk/src/staged.rs`](../../apps/desktop/crates/rv-gtk/src/staged.rs)
- [`apps/desktop/crates/rv-desktop/src/spell.rs`](../../apps/desktop/crates/rv-desktop/src/spell.rs)
- [`apps/desktop/crates/rv-gtk/src/chat.rs`](../../apps/desktop/crates/rv-gtk/src/chat.rs)
- [`apps/desktop/crates/rv-core/src/compose.rs`](../../apps/desktop/crates/rv-core/src/compose.rs)
- [`apps/desktop/crates/rv-core/src/completion.rs`](../../apps/desktop/crates/rv-core/src/completion.rs)
- [`apps/desktop/crates/rv-core/src/actions.rs`](../../apps/desktop/crates/rv-core/src/actions.rs)
- [`apps/desktop/crates/rv-core/src/outbox.rs`](../../apps/desktop/crates/rv-core/src/outbox.rs)
- [`apps/desktop/crates/rv-core/src/store.rs`](../../apps/desktop/crates/rv-core/src/store.rs)
- [`apps/desktop/crates/rv-core/src/session.rs`](../../apps/desktop/crates/rv-core/src/session.rs)
- [`apps/desktop/macos/Sources/RocketVibe/Composer.swift`](../../apps/desktop/macos/Sources/RocketVibe/Composer.swift)
- [`apps/desktop/macos/Sources/RocketVibe/RoomView.swift`](../../apps/desktop/macos/Sources/RocketVibe/RoomView.swift)
- [`apps/desktop/macos/Sources/RocketVibe/ThreadView.swift`](../../apps/desktop/macos/Sources/RocketVibe/ThreadView.swift)
- [`apps/desktop/macos/Sources/RocketVibeKit/RoomModel.swift`](../../apps/desktop/macos/Sources/RocketVibeKit/RoomModel.swift)
