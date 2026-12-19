# DEC-20261218-b07a30 A Slack huddle page opens already signed in

**Kind** Rule

**Status** active

**Who** The maintainer did not want a second sign-in for a huddle. The mechanism's authorship is not recorded; implemented in 44ed3de8e and a3557ad83.

**When** 2026-10-15

**What** When a huddle is not carried natively, its Slack web page opens signed in with the account's d cookie: on GTK Linux in a temporary Chromium app window (cookie set over the debugging protocol as a session cookie, profile 0700 and deleted on close, the browser killed with the app); on GTK off Linux and on SwiftUI in the app's call window with the cookie in its store; on Android in Slack's app or the system browser. The plain call window stays the last fallback.

**Why** A huddle should not ask for a second sign-in; WebKitGTK has no WebRTC, so Linux needs a Chromium window, while WebView2 and WKWebView can carry the page.

**Where** `crates/rv-slack/src/browser_login.rs#open_signed_in`, `apps/desktop/crates/rv-core/src/session.rs#open_huddle_window`, `apps/desktop/crates/rv-gtk/src/chat.rs#open_huddle_page`, `apps/desktop/crates/rv-gtk/src/call_window.rs#open_slack`, `apps/desktop/macos/Sources/RocketVibe/CallWindow.swift`, `apps/mobile/app/call/[callId].tsx`, `packages/provider-slack/src/calls.ts#slackCalls`

**Tests** `crates/rv-slack/src/browser_login.rs` (unit tests), `packages/provider-slack/src/emojis.test.ts` (huddle links)

**Evidence** Moved from brain/decisions.md, section 'Slack huddles open signed in on GTK Linux, in the browser elsewhere (2026-10-15)'. Commit 44ed3de8e; a3557ad83 moved off-Linux desktops from the system browser to the app's window. Since 2026-11-06 huddles are carried natively first (brain/architecture/native-calls.md) and this is the fallback. No test opens a signed-in huddle window.

**Revisit** When native huddles cover every platform, or Slack stops accepting the d cookie alone.
