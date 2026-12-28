# DEC-20261228-7f9d4b Desktop chat controls

**Kind** Rule

**Status** active

**Who** The maintainer chose the interaction. The implementation agent chose the layout and storage defaults.

**When** 2026-12-28

**What** Offer an account menu at the head of the room list and a persistent pinnable column. Preserve prior rail visibility for configured accounts. Keep formatting inside the composer, with a persistent Aa toggle and Send at bottom right. Use symbolic emoji categories, named sections, search, skin tone and account history in GPUI, GTK and SwiftUI.

**Why** An identifiable account and an unread indicator keep compact navigation usable. People with many accounts can keep their one-click column. A stable send target and labelled sections keep the controls predictable as the draft or selection changes.

**Where** `apps/desktop/crates/rv-core/src/emoji_picker.rs`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/src/lib.rs`, `apps/desktop/crates/rv-desktop/src/lib.rs`, `apps/desktop/crates/rv-desktop/src/server_rail.rs#initialize_visibility`, `apps/desktop/crates/rv-ffi/src/emoji_picker.rs`, `apps/desktop/crates/rv-ffi/src/lib.rs`, `apps/desktop/crates/rv-ffi/src/writing.rs#format_message`, `apps/desktop/crates/rv-gpui/src/assets.rs`, `apps/desktop/crates/rv-gpui/src/chat.rs`, `apps/desktop/crates/rv-gpui/src/composer.rs`, `apps/desktop/crates/rv-gpui/src/composer_view.rs#formatting`, `apps/desktop/crates/rv-gpui/src/emoji_picker.rs`, `apps/desktop/crates/rv-gpui/src/keys.rs`, `apps/desktop/crates/rv-gpui/src/rail.rs#Rail`, `apps/desktop/crates/rv-gpui/src/sidebar.rs`, `apps/desktop/crates/rv-gpui/src/window.rs`, `apps/desktop/crates/rv-gtk/src/chat.rs`, `apps/desktop/crates/rv-gtk/src/composer.rs`, `apps/desktop/crates/rv-gtk/src/emoji_picker.rs`, `apps/desktop/crates/rv-gtk/src/rail.rs#Rail`, `apps/desktop/crates/rv-gtk/src/style.rs`, `apps/desktop/crates/rv-gtk/src/window.rs`, `apps/desktop/macos/Sources/RocketVibe/ChatView.swift#ServerRail`, `apps/desktop/macos/Sources/RocketVibe/Composer.swift#Composer`, `apps/desktop/macos/Sources/RocketVibe/Details.swift#EmojiPicker`, `apps/desktop/macos/Sources/RocketVibe/RocketVibeApp.swift`, `apps/desktop/macos/Sources/RocketVibe/RoomView.swift`, `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift#setRailHidden`, `docs/protocol/rocketchat-inventory.json`, `docs/protocol/rocketchat-inventory.md`.

**Tests** `apps/desktop/crates/rv-core/tests/emoji_picker.rs`, `apps/desktop/crates/rv-desktop/tests/server_switcher.rs`, `apps/desktop/crates/rv-ffi/tests/composer.rs`.

**Evidence** The maintainer requested an always-open option and unified controls. Implementation defaults include compact navigation on fresh installs, visible formatting on desktop and 16 recent emoji per account.

**Revisit** When platform navigation conventions or the supported emoji catalog change.

**Supersedes** DEC-20261218-c68595
