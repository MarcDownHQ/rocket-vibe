# DEC-20270102-8e3fd0 Coordinate local hold in the TypeScript Teams controller

**Kind** Rule

**Status** active

**Who** Implementer choice for the TypeScript controller using DEC-20270102-b5962e.

**When** 2027-01-02

**What** Require a media engine with hold actions, status and media acknowledgement. Start the media stop on the press. Wait up to two seconds from the press for a share stop answer and require confirmation of local silence before sending Hold. End the call if changing media fails or takes over two seconds. Keep processing offers, address updates, keep-alives and hang-up while the request runs. A replacement inherits local silence and requires an explicit return. Keep evidence of the peer's hold hidden until two seconds after media returns.

**Why** Posting Hold before local capture and playback stop risks transmitting while the user expects silence. Waiting inside the offer queue can block the answer needed to stop sharing. A call replacement cannot use the old Resume address. During our hold the peer's audio direction can temporarily mirror ours.

**Where** `packages/provider-api/src/calls.ts`, `packages/provider-teams/src/holdControl.ts`, `packages/provider-teams/src/running.ts`.

**Tests** `packages/provider-teams/src/running.test.ts`.

**Evidence** Fake calls exercise both directions, a moving media connection during a pending Hold, a delayed share stop, the media deadline, an interrupted request, retry, and remote audio updates on either side of the grace period.

**Revisit** Verify the deadlines and playback bot identification on a live Teams call when the native UI connects the optional control. The desktop controller is separate work.
