# DEC-20261218-3f56f2 A server's kind and sign-in options are probed anonymously under a bounded request

**Kind** Rule

**Status** active

**Who** Unknown who asked; the mobile probe landed in 2f39821cc and provider discovery in 205b19697, the desktop probe in 19001f073, the provider branches with each provider.

**When** 2026-07-10

**What** Before anyone signs in, the login screen decides what a typed address is with anonymous calls only: the kind the user forced (kChat, Slack, Teams, Mattermost, or when a proxy fools the probe) or kChat's host, otherwise Vibez discovery first (a server positively identified as Vibez never falls back to Rocket.Chat), then Mattermost by its own probe, then Rocket.Chat by `/api/info` (reached outside `/api/v1/` with the longest timeout) and `settings.public` read together; every probe goes through the REST client, whose deadline also covers a stalled response body, and the resulting profile says which sign-in paths, second factors, E2EE and recovery the screen offers.

**Why** The sign-in screen must show the right form without credentials, and guessing the wrong provider would send credentials to the wrong protocol; a request left hanging behind a reverse proxy or captive portal once froze the login screen for good, and an anonymous probe must not, on a 401, sign out an existing account of that server.

**Where** `apps/mobile/lib/server.ts#probeServer` `apps/mobile/lib/serverKind.ts#discoverServer` `apps/mobile/lib/rest.ts#outsideApiV1` `apps/desktop/crates/rv-core/src/server.rs#probe_as` `apps/desktop/crates/rv-core/src/server.rs#profile_from` `apps/desktop/macos/Sources/RocketVibeKit/LoginModel.swift`

**Tests** `apps/mobile/lib/server.test.ts` `apps/mobile/lib/requestDeadline.test.ts` `apps/desktop/crates/rv-core/src/server.rs` `.github/workflows/desktop.yml`

**Evidence** Mobile Rocket.Chat probe since 2f39821cc (2026-07-10); kinds and native-first discovery 205b19697 (2026-09-30); desktop probe 19001f073 (2026-09-24); body deadline 6c9a0f834 (2026-10-11). brain/architecture/rocket-chat-facts.md: unauthenticated `/api/info` lives outside `/api/v1/` and needs the maximum timeout, and the anonymous-401 behaviour is a probed 8.5.1 fact.

**Revisit** When a new provider kind joins the login screen, a provider can be recognised from its address alone (skip its network probe), or a server can no longer be identified anonymously.
