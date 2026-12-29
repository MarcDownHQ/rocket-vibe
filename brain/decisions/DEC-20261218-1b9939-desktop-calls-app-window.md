# DEC-20261218-1b9939 Desktop calls open in an app window locked on origin

**Kind** Rule

**Status** active

**Who** unknown, implemented in ffcf1e5ce.

**When** 2026-09-30

**What** Calls open in WebView2 on Windows and WKWebView on macOS with the origin rule written once in rv-core; on Linux a Chromium-family browser opens in --app mode, else the default browser.

**Why** The call page holds camera and microphone so it must stay on the server's origin; Linux distributions build WebKitGTK without WebRTC.

**Where** `apps/desktop/crates/rv-core/src/call.rs#same_origin`; `apps/desktop/crates/rv-core/src/call.rs#allowed`; `apps/desktop/crates/rv-gtk/src/call_window.rs` `apps/desktop/crates/rv-desktop/src/call_browser.rs`; `apps/desktop/crates/rv-native/src/windows_call.rs`; `apps/desktop/crates/rv-native/src/macos_call.rs`.

**Tests** `apps/desktop/crates/rv-core/src/call.rs` unit tests.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. rv-core origin rule ffcf1e5ce (2026-09-30).

**Revisit** If distributions ship WebKitGTK with WebRTC.
