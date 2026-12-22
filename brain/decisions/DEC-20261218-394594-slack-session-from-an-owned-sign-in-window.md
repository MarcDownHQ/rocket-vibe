# DEC-20261218-394594 Slack sessions come from a sign-in surface the app owns

**Kind** ADR

**Status** active

**Who** Unknown who chose. Implemented in ca77d68fb (browser pairing), a3557ad83 (desktop in-app window) and dc435f86d (Android web view).

**When** 2026-10-10

**What** A Slack account's session (the HttpOnly d cookie and each workspace's xoxc token) is taken from a sign-in surface the app owns, never from an existing browser profile, and each workspace is validated with auth.test before use. Desktops sign in in a window of the app on a non-persistent store (WebKitGTK on Linux, WebView2, WKWebView) whose cookies are read then wiped; Android signs in in its sign-in web view. The saved account keeps token, team id and cookie in the keychain record with no expiry, until Slack refuses the session. The earlier route, a helper driving a fresh temporary Chromium profile over loopback CDP and encrypting the chosen session to a one-use X25519 key (HKDF-SHA256, AES-256-GCM, domain rocketvibe-slack-handoff-v1, so a Teams answer is rejected), stays in the code but no interface reaches it.

**Why** Users should not copy raw session credentials into a form, and a fresh profile the app owns cannot expose another account's cookies. Slack offers no refresh contract for these sessions, so none is assumed.

**Alternatives** The manual token and cookie form it replaced; attaching to the user's existing browser profile.

**Consequences** An unofficial session Slack may revoke at any time; the pairing route is unreached code until removed.

**Where** `crates/rv-slack/src/browser_login.rs#from_window`, `crates/rv-slack/src/browser_login.rs#window_done`, `crates/rv-slack/src/handoff.rs#Pairing`, `packages/provider-slack/src/webSignIn.ts#signInFromWeb`, `packages/provider-slack/src/handoff.ts#Pairing`, `apps/desktop/crates/rv-gtk/src/slack_window.rs`, `scripts/slack-browser-signin.mjs`, `scripts/slack/session.mjs` `scripts/slack/browser.mjs` `scripts/slack/cdp.mjs` `scripts/slack/server.mjs` `scripts/slack/browser-page.html` `scripts/slack/browser-page.js`, `apps/mobile/ui/slackSignIn.tsx`, `crates/rv-slack/src/account.rs`, `packages/provider-slack/src/auth.ts#loginSlack`

**Tests** `crates/rv-slack/src/browser_login.rs` (unit tests), `crates/rv-slack/src/handoff.rs` (unit tests), `packages/provider-slack/src/handoff.test.ts`, `packages/provider-slack/src/webSignIn.test.ts` `scripts/slack/server.test.mjs`, `scripts/slack/session.test.mjs`, `docs/protocol/fixtures/slack-handoff.json` (synthetic handoff fixture shared by the Rust and TypeScript tests), `crates/rv-slack/src/account.rs`, `packages/provider-slack/src/auth.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Slack uses an owned browser and encrypted workspace pairing (2026-10-10)'. Commits ca77d68fb (2026-10-10), a3557ad83 and dc435f86d (2026-10-17). The legacy note that Android still accepts a pasted token and cookie no longer holds: its login screen offers only the web view.

**Revisit** When Slack offers a usable user-session OAuth, or when the unreached pairing route is removed.
