# DEC-20270101-36111a Teams share takeover

**Kind** Rule

**Status** active

**Who** The maintainer requires reliable screen sharing in both directions. The implementing agent chose the confirmation and its timing.

**When** 2027-01-01

**What** Before starting a Teams share while another person presents, ask whether to replace their share. Cancel, dismiss or a change of presenter leaves capture off. Stopping one's own share remains immediate.

**Why** A new Teams presentation interrupts the person already sharing. A choice made for one speaker must not interrupt the next.

**Where** `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-gpui/src/native_call.rs`, `apps/desktop/crates/rv-gtk/src/native_call.rs`, `apps/desktop/crates/rv-ffi/src/jitsi_call.rs`, `apps/desktop/macos/Sources/RocketVibe/Voice.swift`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/mobile/app/call/[callId].tsx`, `apps/mobile/lib/callStage.ts`, `apps/mobile/ui/messages.ts`.

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs`, `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-core/tests/teams_media.rs`, `apps/mobile/lib/callStage.test.ts`.

**Evidence** The two-party call fixture models each side taking over in turn. In the desktop media tests, the first share can be requested after negotiation while the connection still reports Connecting. The controller accepts that request if nobody else presents. A takeover waits for a connected call and requires confirmation for the current presenter. A live Teams call remains to be checked.

**Revisit** If Teams offers concurrent presentations or can change presenters while the system capture chooser is open, check the handoff again at negotiation.
