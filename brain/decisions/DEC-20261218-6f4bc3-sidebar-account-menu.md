# DEC-20261218-6f4bc3 An account menu at the sidebar's foot and labelled plus menus

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-09

**What** The desktop sidebar's account block shows a gear opening Settings, Server administration (for an administrator) and Sign out; the header's plus is a menu naming its entries, and the Direct messages and Channels headers carry their own plus where the server allows; mobile keeps its header gear and labelled rows.

**Why** Sign out sat next to the header plus, and a bare plus said nothing about what it adds.

**Where** `apps/desktop/crates/rv-gtk/src/chat.rs#account_menu`; `apps/desktop/macos/Sources/RocketVibe/ChatView.swift`.

**Tests** `.github/workflows/desktop.yml`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Recorded in 043387c75. No dedicated test.

**Revisit** If the sidebar layout is redesigned.
