# DEC-20261229-6126b9 Chat polish

**Kind** Rule

**Status** active

**Who** The maintainer requested motion, spacing, clearer account selection, visible overflow and normal-size unknown shortcodes. The implementation agent chose the controls.

**When** 2026-12-29

**What** Keep account switching in one place. A pinned column leaves an unpin action in the header. Mark the current account with a tinted row and an accent bar. Animate the rail and pickers using native transitions or a short reveal. Show formatting overflow with scrollbars, arrows or a menu. Enlarge an emoji-only message only if every shortcode resolves.

**Why** Duplicate switching controls and clipped labels hide the purpose of the actions. Emoji parsers can classify arbitrary shortcodes as emoji before the account catalog is known.

**Where** `docs/protocol/rocketchat-inventory.json`, `docs/protocol/rocketchat-inventory.md`, `apps/desktop/crates/rv-gpui/src/composer.rs`, `apps/desktop/crates/rv-gpui/src/composer_view.rs`, `apps/desktop/crates/rv-gpui/src/emoji_picker.rs`, `apps/desktop/crates/rv-gpui/src/rail.rs`, `apps/desktop/crates/rv-gpui/src/rich.rs`, `apps/desktop/crates/rv-gpui/src/sidebar.rs`, `apps/desktop/crates/rv-gpui/src/ui.rs`, `apps/desktop/crates/rv-gtk/src/chat.rs`, `apps/desktop/crates/rv-gtk/src/composer.rs`, `apps/desktop/crates/rv-gtk/src/emoji_picker.rs`, `apps/desktop/crates/rv-gtk/src/markdown_view.rs`, `apps/desktop/crates/rv-gtk/src/rail.rs`, `apps/desktop/crates/rv-gtk/src/smoke.rs`, `apps/desktop/crates/rv-gtk/src/style.rs`, `apps/desktop/crates/rv-gtk/src/widgets.rs`, `apps/desktop/macos/Sources/RocketVibe/BodyView.swift`, `apps/desktop/macos/Sources/RocketVibe/ChatView.swift`, `apps/desktop/macos/Sources/RocketVibe/NotesView.swift`, `apps/mobile/ui/emojiPicker.tsx`, `apps/mobile/ui/formatRow.tsx`, `apps/mobile/ui/formatScroll.ts`, `apps/mobile/ui/messages.ts`, `apps/mobile/ui/serverRail.tsx`.

**Tests** `apps/mobile/ui/formatScroll.test.ts`, `apps/desktop/crates/rv-gpui/src/ui.rs`, `apps/desktop/crates/rv-gpui/src/rich.rs`, `apps/desktop/crates/rv-gtk/src/smoke.rs`.

**Evidence** The prior compact switcher remained available when pinned. In a narrow window the translation label could be cut off. Android already slides both panels and validates emoji before enlarging a block.

**Revisit** When the composer or server switcher changes layout.
