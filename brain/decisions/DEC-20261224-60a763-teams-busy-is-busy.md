# DEC-20261224-60a763 Choosing Busy on Teams sets Busy, not Do not disturb

**Kind** Rule

**Status** active

**Who** The maintainer (2026-12-24).

**When** 2026-12-24

**What** The app's `busy` is written to Teams as the forced availability `Busy`, never `DoNotDisturb`. Someone else's `DoNotDisturb` still reads as busy. `Offline` is sent with the activity `OffWork`.

**Why** `DoNotDisturb` stops the notifications of the account's official Teams clients and shows colleagues a status the user did not choose.

**Where** `crates/rv-teams/src/service.rs#presence_availability` `packages/provider-teams/src/presence.ts#statusAvailability` `packages/provider-teams/src/client.ts#forcedAvailability`

**Tests** `crates/rv-teams/src/service.rs#availability_maps_onto_presence` `packages/provider-teams/src/presence.test.ts`

**Evidence** Finding of a comparison with other Teams clients, one of which documents `Busy` among the availabilities Teams' own client can force. Probed on 2026-12-24: `Busy` alone is applied, `Offline` alone is answered 200 and ignored, and applied with `OffWork`. Refines DEC-20261218-c6879d.

**Revisit** If the apps offer Do not disturb as a state of its own.
