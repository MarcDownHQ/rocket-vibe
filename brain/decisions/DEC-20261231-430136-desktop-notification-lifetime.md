# DEC-20261231-430136 Desktop notification lifetime

**Kind** Rule

**Status** active

**Who** The maintainer requires stale desktop notifications to clear, including calls answered on another device. The implementing agent chose the timeout and ordering safeguards.

**When** 2026-12-31

**What** Only the current ring can own an actionable call popup. On Linux request a transient normal-priority popup for eight seconds and still withdraw it on resolution. Only the latest outstanding message picture request for a room can publish. A settled unread-to-read change withdraws the room in its own account, even when the total badge is unchanged.

**Why** Some shells keep critical notifications forever, even after the sender requests withdrawal. Network frames, picture downloads and notification server replies can complete out of order.

**Where** `apps/desktop/crates/rv-gpui/src/notifier/desktop.rs`, `apps/desktop/crates/rv-gtk/src/notifier.rs`, `apps/desktop/crates/rv-core/src/session.rs#teams_call`, `crates/rv-whatsapp/engine/src/engine.rs`, `crates/rv-whatsapp/engine/src/calls.rs#finish_ring`, `apps/desktop/crates/rv-core/src/supervisor.rs#UnreadRooms`, `apps/desktop/crates/rv-desktop/src/notifications.rs#RoomNotices`, `apps/desktop/crates/rv-gpui/src/notifier.rs`, `apps/desktop/crates/rv-gpui/src/window_notify.rs`, `apps/desktop/crates/rv-gpui/src/window.rs`, `apps/desktop/crates/rv-gtk/src/window.rs`, `apps/desktop/crates/rv-ffi/src/background.rs`, `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`.

**Tests** `apps/desktop/crates/rv-gpui/src/notifier/desktop/tests.rs`, `apps/desktop/crates/rv-core/src/session.rs`, `apps/desktop/crates/rv-core/src/supervisor.rs`, `apps/desktop/crates/rv-desktop/src/notifications.rs`, `.github/workflows/desktop.yml`, `crates/rv-whatsapp/engine/src/engine.rs`.

**Evidence** The WhatsApp handler can deliver an outcome without a normal call action. Teams can send a correlated end before its invitation. The Linux notification service can retain a visible snapshot after CloseNotification.

**Revisit** Revisit when the platforms provide reliable expiry and withdrawal across shells.
