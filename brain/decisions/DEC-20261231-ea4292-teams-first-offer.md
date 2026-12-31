# DEC-20261231-ea4292 Teams first offer leaves at once, with twelve candidates

**Kind** Rule

**Status** active

**Who** The maintainer asked for Teams calls that can be relied on and for the five second wait to go. The implementing agent chose the limits and the order of the candidates.

**When** 2026-12-31

**What** On desktop, an offer or answer to Teams that waits for candidates leaves once each kind of relay asked for (UDP, TCP, TLS) answered once or was refused from every network and nothing new came for 100 ms, and 1.3 s after it was made at the latest, unless it has no candidate at all: then 5 s, as before. Other providers keep their wait. On every app, a section of an SDP for Teams lists at most twelve UDP candidates. With more, these stay: a relay reached over UDP, one over TCP or TLS, the first network's own, one of each other network, then the rest in order. The desktop engine puts the default route's network first.

**Why** libwebrtc gathers for the whole call here, so that a change of network is followed, and then never says gathering is complete. Every call therefore waited the full five seconds before it rang or was heard. A machine with containers or a VPN gathers dozens of candidates, and two other projects report that Teams' desktop client refuses such a list (406, 4122).

**Where** `apps/desktop/voice/src/gathering.rs`, `apps/desktop/voice/src/call.rs#waited`, `apps/desktop/voice/src/main.rs`, `crates/rv-call/src/lib.rs#leaves_early`, `crates/rv-teams/src/sdp.rs#capped`, `packages/provider-teams/src/calling.ts#capped`

**Tests** `apps/desktop/voice/src/gathering.rs`, `apps/desktop/crates/rv-core/tests/teams_media.rs#the_first_offer_and_answer_leave_at_once`, `crates/rv-teams/src/sdp.rs#a_crowded_machines_offer_lists_twelve_candidates`, `packages/provider-teams/src/calling.test.ts`

**Evidence** Between two real sidecars with no relay, the offer went from 5.1 s to 0.3 s and the answer took 0.2 s; with a relay that never answers both took 1.4 s, and one that answered after 0.8 s was in both. The limit of twelve was not measured against Teams: how many it accepts is unknown. See [native calls](../architecture/native-calls.md#teams-calls-placed-from-a-chat-audio-2026-11-06).

**Revisit** When the number Teams accepts is measured, or when relays often answer later than 1.3 s.
