# DEC-20261231-d2b2e1 In a Teams call with one person, a share waits for its turn and theirs always shows

**Kind** Rule

**Status** active

**Who** The maintainer requires that screen sharing works both ways in a Teams call (2026-12-31). The implementing agent chose the figures and the rule on whose a video is.

**When** 2026-12-31

**What** In a call no media server carries, this side's share or camera waits for its turn, and the other side's videos show whatever the list of people says.

- An offer of this side's that Teams refuses because another negotiation runs (491), or leaves unanswered for 35 s, goes out again after 0.2 to 1.5 s, then 2, 4, 8 s, then every 10 s, for 90 s in all. The share says it is starting meanwhile, with no notice. After 90 s, or at once on another refusal, it ends as refused.
- When Teams' own offer is answered, this side's goes out right after it and the waits start over.
- A share or a camera taken back while it waits sends nothing.
- In a call no media server carries, every video of the other side is the one person listed's, bots and recorders aside. With nobody listed, or several, it is the person the call was placed to, answered from or transferred to, who joins the list for as long as their video shows.

**Why** Teams' desktop client was seen refusing changes for about 50 s after it placed a call. Four tries in 6 s lost the share, and only pressing again until it worked got it through. The other side's screen was shown only when the list of people held exactly one entry. A list that was late or lost, or one with a recorder in it, hid it, or took it off the screen. The first wait stays short and random because two sides offering at once settle in under a second.

**Where** `apps/desktop/crates/rv-core/src/teams_call/running.rs#Retry`, `apps/desktop/crates/rv-core/src/teams_call/running.rs#other_side`, `apps/desktop/crates/rv-core/src/teams_call.rs#Other`, `packages/provider-teams/src/running.ts#Retry`, `packages/provider-teams/src/running.ts#otherSide`, `packages/provider-teams/src/calls.ts`, `apps/mobile/modules/voice/ios/PeerCall.swift`, `apps/mobile/modules/voice/ios/VoiceModule.swift`

**Tests** `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/crates/rv-core/tests/voice.rs`, `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs`, `packages/provider-teams/src/running.test.ts`

**Evidence** The 50 s were measured on Teams' desktop client by another project, in three live calls, whose authors do not know whether their own answer caused them. The scripted tests cover a share pressed while Teams is busy, taken back, refused for good, and the other side's screen with nobody listed and with a recorder. Not run: a live Teams call, iOS.

**Revisit** After a live call in which Teams' desktop client rings this app and this side shares within 5 s, which tells whether we meet those 50 s.
