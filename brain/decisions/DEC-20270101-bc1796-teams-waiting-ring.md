# DEC-20270101-bc1796 Teams waiting ring

**Kind** Rule

**Status** active

**Who** The maintainer requested reliable Teams calls. The implementing agent chose the queue and per-invitation action keys.

**When** 2027-01-01

**What** Keep each later invitation until its own deadline. Show the oldest live one after the prompt closes. Preserve each offer and rejection link, even when two calls name the same chat. Report an unanswered waiting call as missed and clear a pickup elsewhere silently.

**Why** Dropping a second invitation or overwriting the first offer makes the answer and decline actions unreliable. A queued call does not earn an extra ringing interval.

**Where** `apps/desktop/crates/rv-core/src/call_ring.rs`, `apps/desktop/crates/rv-core/src/session.rs`, `apps/desktop/crates/rv-core/src/teams_call.rs`, `apps/desktop/crates/rv-gpui/src/window_rings.rs`, `apps/desktop/crates/rv-gtk/src/window.rs`, `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`, `apps/mobile/lib/teamsRings.ts`, `apps/mobile/ui/callRing.tsx`, `apps/mobile/ui/teamsRings.ts`, `crates/rv-teams/src/frames.rs`, `packages/provider-api/src/provider.ts`, `packages/provider-teams/src/index.ts`, `packages/provider-teams/src/trouter.ts`.

**Tests** `apps/desktop/crates/rv-core/src/call_ring.rs`, `apps/desktop/crates/rv-core/src/session.rs`, `apps/mobile/lib/teamsRings.test.ts` and `packages/provider-teams/src/calls.test.ts`.

**Evidence** Timed tests cover a call arriving five seconds into another ring, a caller giving up while waiting, pickup elsewhere and deadline expiry. Provider tests cover independent links and account handoff.

**Revisit** Review connected-call handoff independently of the queue of unanswered invitations.
