# DEC-20261218-ac90a4 kChat signs in as Infomaniak's own kChat app

**Kind** Rule

**Status** active

**Who** unknown, recorded in bed874534; the personal-token fallback was dropped on 2026-10-17.

**When** 2026-10-08

**What** The kChat PKCE sign-in reuses the client id and redirect of Infomaniak's open-source kChat mobile app; the apps offer a single sign-in button.

**Why** Infomaniak has no public OAuth client for third parties; personal use only, like the rest of the project.

**Where** `apps/mobile/providers/mattermost/kchatOAuth.ts#KCHAT_CLIENT_ID`; `apps/mobile/providers/mattermost/kchatOAuth.ts#KCHAT_REDIRECT`; `apps/desktop/crates/rv-core/src/mattermost/oauth.rs`.

**Tests** `apps/mobile/providers/mattermost/kchat.test.ts`; `apps/mobile/lib/systemLinks.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Other servers'.

**Revisit** If Infomaniak publishes a third-party OAuth client or objects to the reuse.
