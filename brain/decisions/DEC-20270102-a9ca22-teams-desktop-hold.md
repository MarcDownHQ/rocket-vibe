# DEC-20270102-a9ca22 Coordinate Hold and Resume in the desktop Teams controller

**Kind** Rule

**Status** active

**Who** Implementer choice for the desktop equivalent of DEC-20270102-8e3fd0 using DEC-20270102-b5962e.

**When** 2027-01-02

**What** Offer Hold only on an answered one-to-one call with a trusted Hold link. Start the sidecar media stop independently of negotiations. Require its acknowledgement and wait up to two seconds from the press for Teams to acknowledge a share stop. Use the current link at dispatch. Preserve silence on refusal and across call replacement. A replacement needs an explicit return and cannot use the previous Resume address. Suppress peer hold evidence during local hold and for two seconds after media returns. Treat new bot IDs in a pair during that interval as music until they leave.

**Why** A stalled negotiation must leave the user able to stop capture and playback. The offer loop handles the answer needed to stop sharing. A replaced call has separate controls. Teams can mirror the local hold through the other participant's audio direction.

**Where** `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-core/src/teams_call/running/hold.rs`. The generated inventories are `docs/protocol/rocketchat-inventory.json` and `docs/protocol/rocketchat-inventory.md`.

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/crates/rv-core/tests/support/fake_voice_sidecar.rs`.

**Evidence** Simulated calls exercise ineligible calls, a share stop during a link change, a stalled offer, queued Resume, refusals, hang-up, a gone address, mirrored audio, a playback bot and call replacement.

**Revisit** Verify bot identification and the share and peer timeouts with a second Teams account when the native controls are exposed.
