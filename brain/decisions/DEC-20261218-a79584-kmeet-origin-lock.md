# DEC-20261218-a79584 A kMeet call opens only on kMeet's origin

**Kind** Rule

**Status** active

**Who** The review of the Mattermost branch decided.

**When** 2026-10-09

**What** Both apps accept a kChat call URL only on https://kmeet.infomaniak.com, in the post and again at join.

**Why** The URL comes from a custom_call post any member can write, and the call view holds camera and microphone; the WebView exception keeps its bound, an origin no message can choose.

**Where** `apps/mobile/providers/mattermost/kmeet.ts#kmeetCalls`; `apps/desktop/crates/rv-core/src/mattermost/translate.rs#KMEET_ORIGIN`; `apps/desktop/crates/rv-core/src/mattermost/translate.rs#is_kmeet`. `apps/mobile/lib/providerCalls.ts#mountProviderCalls`

**Tests** `apps/mobile/lib/call.test.ts`; `apps/mobile/lib/providerCalls.test.ts`; `apps/desktop/crates/rv-core/tests/mattermost.rs`.

**Evidence** Moved from brain/decisions.md, section 'Other servers'. Recorded in a5de5d602.

**Revisit** If Infomaniak moves kMeet to another origin.
