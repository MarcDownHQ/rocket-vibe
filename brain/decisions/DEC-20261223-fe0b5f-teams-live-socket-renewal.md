# DEC-20261223-fe0b5f A Teams live socket is renewed at each step and reopened after sleep

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of the Teams audit to be fixed (2026-12-23); an agent chose the rules below.

**When** 2026-12-23

**What** A Skype token refused at the allocation, the handshake, the socket or the registrar is asked for anew once. A registration that fails to renew is tried again, from five seconds up to two minutes apart, while the held one has more than a minute left; then the socket is opened again. On the desktops a wall clock more than ten seconds ahead of the monotonic one means the machine slept, and the socket is opened again at once. An answer to a pushed request carries that request's own headers, and an event that asks for an acknowledgement gets one. Typing is sent at most every 20 seconds per room, never in a channel.

**Why** One refused token or one failed renewal left the account connected and silent until the next reconnection. After sleep the socket looks open for minutes while Trouter has dropped it.

**Where** `crates/rv-teams/src/live.rs` `crates/rv-teams/src/frames.rs` `packages/provider-teams/src/trouter.ts#TeamsTrouter` `packages/provider-teams/src/index.ts`

**Tests** `crates/rv-teams/src/live.rs` `crates/rv-teams/src/frames.rs` `packages/provider-teams/src/reliability.test.ts`

**Evidence** Findings of a comparison with other Teams clients, replayed on fake sockets. No live run. Extends DEC-20261218-2fbeb9.

**Revisit** If a live run shows Trouter refusing one of these renewals.
