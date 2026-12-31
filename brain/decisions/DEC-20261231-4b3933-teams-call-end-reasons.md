# DEC-20261231-4b3933 Teams call end reasons

**Kind** Rule

**Status** active

**Who** The maintainer requires Teams calls that can be relied on in place of Teams' web client. The implementing agent chose the mapping and the words.

**When** 2026-12-31

**What** A Teams call that ends says why from Teams' code and sub-code, and from whether anyone had answered: declined, busy, no answer, not available, not allowed, not found, cancelled, answered on another device, audio refused, timed out, removed, or a Teams failure. Codes this client does not know are shown as they are. None of these opens Teams. Accepting a ring whose caller just gave up says the call was cancelled, and never falls back to joining or placing a call.

**Why** Every end but a Teams failure read "the other side ended the call", and an unanswered call read as a failure of Teams. A caller who gave up during Accept made the app fall back to the chat's call link, which rings them.

**Where** `crates/rv-teams/src/calling.rs#End`, `apps/desktop/crates/rv-core/src/voice.rs#explained`, `apps/desktop/crates/rv-core/src/teams_call.rs#pick_up`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-core/src/i18n.rs`, `packages/provider-teams/src/calling.ts#endReason`, `packages/provider-teams/src/running.ts`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/ui/messages.ts`

**Tests** `crates/rv-teams/src/calling.rs#an_end_keeps_what_its_codes_mean`, `apps/desktop/crates/rv-core/tests/teams_call.rs`, `packages/provider-teams/src/calling.test.ts`, `packages/provider-teams/src/running.test.ts`

**Evidence** 408/10056 and sub-code 5027 were seen live. The other codes come from a written comparison of public Teams clients made apart from this work, and are checked against synthetic pushes only. See [native calls](../architecture/native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06).

**Revisit** When a live call ends with a code the table words wrongly, or shows its number.
