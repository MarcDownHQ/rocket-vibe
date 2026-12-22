# DEC-20261218-ddb110 rv-native supplies the system integration GLib lacks

**Kind** Rule

**Status** active

**Who** unknown, implemented in 885e2c0f0.

**When** 2026-09-29

**What** rv-native provides clickable toasts and badges on Windows, UNUserNotificationCenter on macOS, tray, single instance and start at login.

**Why** GLib and GTK do not expose these system services on Windows and macOS.

**Where** `apps/desktop/crates/rv-native/src/lib.rs`; `apps/desktop/crates/rv-native/src/windows_notification.rs`; `apps/desktop/crates/rv-native/src/macos_impl.rs`; `apps/desktop/crates/rv-native/src/windows_shell.rs`; `apps/desktop/crates/rv-native/src/macos_shell.rs`. `apps/desktop/crates/rv-native/Cargo.toml` `apps/desktop/crates/rv-native/src/windows_impl.rs` `apps/desktop/crates/rv-gtk/src/badge.rs` `apps/desktop/crates/rv-gtk/src/background.rs`

**Tests** `.github/workflows/desktop.yml` builds it for Windows and macOS.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. First native notifications 885e2c0f0 (2026-09-29). No dedicated unit test.

**Revisit** If GTK gains these integrations.
