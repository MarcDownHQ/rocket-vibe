# DEC-20261218-2fbeb9 Teams live events ride Trouter, one socket per registration

**Kind** Rule

**Status** active

**Who** Unknown who decided; Trouter implemented in 3d4c45122 and 8c2835487, the socket split in ea31c71ca.

**When** 2026-12-08

**What** A Teams account's chat events arrive on a Trouter socket.io 0.9 connection whose endpoint is registered for the chat app, covering every conversation with nothing subscribed per room; calls ring on a second socket of their own, opened with the account and kept through the chat one's losses (DEC-20270101-c13f6a). The client sends the heartbeat Trouter never pushes and registers again before the registration lapses.

**Why** Since December 2026 a calling registration on the chat socket's path silences that socket's chat pushes, which left Teams accounts with neither chat nor ringing until the registrations were split.

**Where** `crates/rv-teams/src/live.rs#registration` `crates/rv-teams/src/live.rs#REGISTER_AGAIN` `crates/rv-teams/src/frames.rs` `packages/provider-teams/src/trouter.ts#TeamsTrouter` `packages/provider-teams/src/trouter.ts#registration`

**Tests** `crates/rv-teams/src/live.rs` `crates/rv-teams/src/frames.rs` `packages/provider-teams/src/provider.test.ts`

**Evidence** Commits 3d4c45122 (Trouter frames, 2026-10-21), 8c2835487 (mobile Trouter), 623557f70 (calling registration, 2026-11-02), ea31c71ca (calls on a socket of their own, 2026-12-08). Found with `crates/rv-teams/examples/teams-live-probe.rs`. No legacy decision entry.

**Revisit** If Trouter accepts both registrations on one path again, or Teams moves chat events off Trouter.
