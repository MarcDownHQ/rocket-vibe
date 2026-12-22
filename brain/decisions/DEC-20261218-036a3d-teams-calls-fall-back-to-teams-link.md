# DEC-20261218-036a3d Teams calls fall back to the conversation's Teams link

**Kind** Rule

**Status** active

**Who** The maintainer chose to handle Teams calls like kChat and Slack, on the provider's own page (2026-10-23).

**When** 2026-10-23

**What** When the app does not carry a Teams call natively, Join and the call button open the conversation's Teams deep link (a chat's /l/chat/ link, a channel's /l/channel/ link with its Graph group id), where the running call shows its own Join. Desktop windows off Linux stay on Microsoft's pages, its sign-in included; Android hands the link to the system, so the Teams app takes it when installed.

**Why** Carrying a call then meant a full WebRTC stack against Microsoft's calling service for one experimental provider, and no captured request gives a per-call join URL.

**Where** `crates/rv-teams/src/translate.rs#chat_link`, `crates/rv-teams/src/translate.rs#channel_link`, `packages/provider-teams/src/translate.ts#chatLink`, `packages/provider-teams/src/translate.ts#channelLink`, `apps/desktop/crates/rv-core/src/teams/sync.rs#page_url`

**Tests** `crates/rv-teams/src/translate.rs` (unit tests), `packages/provider-teams/src/translate.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Teams calls are handed to Teams, not carried (2026-10-23)'. Commit 223ccd6ab. Native Teams calls arrived later (legacy section 'Native Teams signalling lives in the app, not the sidecar', 2026-11-06); this remains the fallback.

**Revisit** When native Teams calls cover every app and call kind, or Teams exposes a per-call join URL.
