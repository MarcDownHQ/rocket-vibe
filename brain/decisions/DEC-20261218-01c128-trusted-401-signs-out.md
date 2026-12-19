# DEC-20261218-01c128 Only a trusted 401 signs out

**Kind** Rule

**Status** active

**Who** unknown for Rocket.Chat, implemented in 69200e4a8 (audit workstream 9); the review of the Mattermost branch decided the Mattermost and kChat side.

**When** 2026-07-30

**What** A 401 signs the account out only when the call was authenticated and the body is the server's own refusal of the token: a Rocket.Chat envelope marker (success, status or errorType), a Mattermost or kChat body that refuses the token but never a wrong current password (`api.user.check_user_password.invalid.app_error`); anonymous calls such as login are skipped, and the error text is never matched.

**Why** Rocket.Chat 8.5 uses 401 for not authenticated and nothing else, but a reverse proxy or Infomaniak's edge answers 401 too, /api/v1/login maps every failure to 401 and Mattermost answers a mistyped password with a full-envelope 401, so signing out on any of them would destroy a valid session; a text whitelist would bring back the zombie state when the server rewords.

**Where** `apps/mobile/lib/rest.ts#understoodResponse` `apps/mobile/lib/rest.ts#isTokenRejected` `apps/mobile/lib/deferredLogout.ts` `apps/mobile/providers/mattermost/client.ts#NOT_THE_TOKEN` `apps/mobile/providers/mattermost/client.ts#MmClient` `crates/rv-provider/src/rest.rs#MATTERMOST_PASSWORD_REFUSED`

**Tests** `apps/mobile/lib/rest.test.ts` `apps/mobile/lib/deferredLogout.test.ts` `apps/mobile/providers/mattermost/kchat.test.ts` `apps/desktop/crates/rv-core/tests/rest.rs` `apps/desktop/crates/rv-core/tests/mattermost.rs`

**Evidence** Moved from brain/decisions.md, sections 'Protocol' and 'Other servers'. Probed on Rocket.Chat 8.5.1 on 2026-07-30, Mattermost 11.11 and kChat (brain/architecture/rocket-chat-facts.md and mattermost-facts.md); workstream 9 commit 69200e4a8; Mattermost side recorded in a5de5d602 (2026-10-09).

**Revisit** If Rocket.Chat starts using 401 for anything but a missing or revoked session, or Mattermost gives revoked tokens a distinct error id.
