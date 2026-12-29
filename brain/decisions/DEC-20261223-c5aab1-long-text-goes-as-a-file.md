# DEC-20261223-c5aab1 A text over the Rocket.Chat limit is offered as a file

**Kind** Rule

**Status** active

**Who** The maintainer reported the failed long message (2026-12-23); an agent chose the offer.

**When** 2026-12-23

**What** The desktop and mobile apps read `Message_MaxAllowedSize`, `Message_AllowConvertLongMessagesToAttachment` and `FileUpload_Enabled` once per session. A longer text (UTF-16 units) is not sent: a dialog offers it as `message.txt`, the quote staying as the caption, or asks to shorten it where the server takes no such file. Cancel keeps the draft. Retry on a failed message over the limit makes the same offer and drops the row once the file is queued. Encrypted rooms and edits have no limit.

**Why** The server refuses every send of such a text, so Retry could never succeed. The offer is what Rocket.Chat's own client makes; sending a file unasked would change what the person posted.

**Where** `apps/desktop/crates/rv-core/src/long_text.rs` `apps/desktop/crates/rv-core/src/lib.rs` `apps/desktop/crates/rv-core/src/session.rs` `apps/desktop/crates/rv-core/src/uploads.rs` `apps/desktop/crates/rv-core/src/i18n.rs` `apps/desktop/crates/rv-gtk/src/attach.rs#offer_file` `apps/desktop/crates/rv-gtk/src/composer.rs` `apps/desktop/crates/rv-gtk/src/staged.rs` `apps/desktop/crates/rv-gtk/src/chat.rs` `apps/desktop/crates/rv-desktop/src/mcp/chat.rs` `apps/desktop/crates/rv-ffi/src/rocket_chat.rs` `apps/desktop/crates/rv-ffi/src/lib.rs` `apps/desktop/macos/Sources/RocketVibeKit/LongText.swift` `apps/desktop/macos/Sources/RocketVibeKit/RoomModel.swift` `apps/desktop/macos/Sources/RocketVibe/Composer.swift` `apps/desktop/macos/Sources/RocketVibe/RoomView.swift` `apps/desktop/macos/Sources/RocketVibe/Modals.swift` `apps/mobile/lib/longText.ts` `apps/mobile/ui/longText.ts` `apps/mobile/ui/realNames.ts` `apps/mobile/ui/composer.tsx` `apps/mobile/ui/messages.ts` `apps/mobile/app/room/[rid].tsx` `apps/mobile/app/thread/[id].tsx`

**Tests** `apps/desktop/crates/rv-core/tests/long_text.rs` `apps/desktop/crates/rv-core/src/long_text.rs` `apps/mobile/lib/longText.test.ts`

**Evidence** Probed 2026-12-23 on 8.5.1: over the limit `chat.sendMessage` answers 400 `error-message-size-exceeded`, and so does the caption of `rooms.mediaConfirm`; `chat.update` and encrypted content pass.

**Revisit** If Rocket.Chat splits or converts long messages itself, or another provider's limit gets the same offer.
