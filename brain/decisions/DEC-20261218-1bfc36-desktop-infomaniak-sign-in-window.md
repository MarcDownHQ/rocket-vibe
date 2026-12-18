# DEC-20261218-1bfc36 The desktop signs in to Infomaniak in its own window

**Kind** Rule

**Status** active

**Who** unknown, recorded in e51a55cf4.

**When** 2026-10-10

**What** The desktop runs the Infomaniak sign-in in an ephemeral embedded page (WebKitGTK on Linux) that shows only https://*.infomaniak.com, grants no camera or microphone and catches the com.infomaniak.chat:// redirect as a navigation.

**Why** Registering the custom scheme would compete with Infomaniak's own app, and its page reaches the scheme by script after 2FA, which browsers refuse to hand to an app without a click; WebKitGTK is already linked for the video player and sign-in needs no WebRTC.

**Where** `apps/desktop/crates/rv-gtk/src/sign_in_window.rs`; `apps/desktop/macos/Sources/RocketVibe/SignInWindow.swift`; `apps/desktop/crates/rv-core/src/mattermost/oauth.rs`.

**Tests** `apps/desktop/crates/rv-core/tests/mattermost.rs`.

**Evidence** Moved from brain/decisions.md, section 'Other servers'.

**Revisit** If Infomaniak's flow can redirect to a loopback address.
