# DEC-20261231-e49553 Teams renamed video section

**Kind** Rule

**Status** active

**Who** The maintainer requires Teams calls and screen sharing to work both ways. The implementing agent chose the mapping and the tests.

**When** 2026-12-31

**What** A video section Teams offers under a mid another kind of section holds in the call is received under that mid followed by `v`, the same one in every later offer, and without the extension that names a packet's mid. An offer the engine refuses leaves the call's layout as it was.

**Why** Each later offer added the renamed section again, so WebRTC refused it for a duplicate mid, and the refused layout then broke every offer after it. With the duplicate gone alone, offers were accepted but the picture never arrived: WebRTC drops packets that name a mid it does not know.

**Where** `crates/rv-teams/src/sdp.rs#video_place`, `packages/provider-teams/src/calling.ts#videoPlace`, `apps/desktop/crates/rv-core/src/teams_call/running.rs#answered_sdp`, `packages/provider-teams/src/running.ts#localAnswer`

**Tests** `crates/rv-teams/src/sdp.rs#a_video_section_on_a_taken_mid_keeps_its_place_in_every_later_offer`, `packages/provider-teams/src/calling.test.ts`, `apps/desktop/crates/rv-core/tests/teams_media.rs#a_side_that_renumbers_its_sections_is_still_heard_and_seen`

**Evidence** The unit tests failed on the parent with the renamed mid twice in one offer. Between two real sidecars the camera did not arrive until the extension was left out. Not run against Teams, nor on an Android device. See [native calls](../architecture/native-calls.md#teams-group-chat-calls-shared-screens-and-upkeep-2026-12-19).

**Revisit** If Teams sends such a section with neither a source nor payload types of its own, which leaves nothing to tell its packets apart.
