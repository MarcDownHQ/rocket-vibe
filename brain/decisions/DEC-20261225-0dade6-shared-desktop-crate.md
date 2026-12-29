# DEC-20261225-0dade6 The desktop code without an interface lives in rv-desktop

**Kind** Rule

**Status** active

**Who** The maintainer asked for a full GPUI port with the GTK app as its reference. The agent chose the crate boundary.

**When** 2026-12-25

**What** `rv-desktop` holds what a Rust desktop app needs besides its interface: the accounts and their keyring items, the folders, the tokio runtime, the language, the logs and the crash log, the packaged data, spell checking and the voice recorder. It depends on `rv-core`, GLib and GStreamer, never on GTK or another toolkit. An interface crate calls it and keeps no copy.

**Why** Two desktop interfaces live side by side during the port. A second copy of the keyring or folder code would let them read different accounts.

**Where** `apps/desktop/crates/rv-desktop/**`, `apps/desktop/crates/rv-desktop/src/accounts.rs#start_chat`, `apps/desktop/crates/rv-gtk/Cargo.toml`, `apps/desktop/crates/rv-gtk/src/main.rs`, `apps/desktop/crates/rv-gtk/src/window.rs`, `apps/desktop/Cargo.toml`, `apps/desktop/crates/rv-gtk/src/background.rs`, `apps/desktop/crates/rv-gtk/src/badge.rs`, `apps/desktop/crates/rv-gtk/src/chat_voice.rs`, `apps/desktop/crates/rv-gtk/src/experimental_preview.rs`, `apps/desktop/crates/rv-gtk/src/gst_stream.rs`, `apps/desktop/crates/rv-gtk/src/login.rs`, `apps/desktop/crates/rv-gtk/src/native_security.rs`, `apps/desktop/crates/rv-gtk/src/updater.rs`, `apps/desktop/crates/rv-gtk/src/whatsapp_link.rs`.

**Tests** `apps/desktop/crates/rv-desktop/src/spell.rs`, `.github/workflows/desktop.yml`.

**Evidence** [The workspace](../architecture/desktop-app.md).

**Revisit** When a single desktop interface is left.
