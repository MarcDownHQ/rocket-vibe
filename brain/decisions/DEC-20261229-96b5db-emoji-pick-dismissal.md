# DEC-20261229-96b5db Emoji pick dismissal

**Kind** Rule

**Status** active

**Who** The maintainer suggested closing after a selection. The implementing agent chose to restore composer focus across clients.

**When** 2026-12-29

**What** Choosing a standard or custom emoji inserts it once, dismisses the picker and returns focus to the draft. Changing category or skin tone leaves the picker available. Reaction pickers still close after one reaction.

**Why** A person can keep typing immediately after inserting an emoji without an extra dismissal or tap.

**Where** `apps/mobile/ui/composer.tsx` `apps/mobile/ui/emojiPicker.tsx` `apps/desktop/crates/rv-gpui/src/composer_view.rs` `apps/desktop/crates/rv-gpui/src/emoji_picker.rs` `apps/desktop/crates/rv-gpui/src/chat_whatsapp.rs` `apps/desktop/crates/rv-gpui/src/reactions.rs` `apps/desktop/crates/rv-gtk/src/composer.rs` `apps/desktop/crates/rv-gtk/src/emoji_picker.rs` `apps/desktop/crates/rv-gtk/src/chat_whatsapp.rs` `apps/desktop/crates/rv-gtk/src/reactions.rs` `apps/desktop/macos/Sources/RocketVibe/Composer.swift` `apps/desktop/macos/Sources/RocketVibe/Details.swift` `apps/web/src/app.ts`

**Tests** `apps/web/tests/conversation-parity.mjs` checks dismissal and typing immediately after insertion.

**Evidence** The previous web test required the picker to remain visible after two choices. Native message pickers also stayed open while reaction pickers closed.

**Revisit** If repeated insertion needs a dedicated gesture.
