# DEC-20270102-ab5c24 Desktop Teams transfer controls

**Kind** Rule

**Status** active

**Who** The implementer chose the inline picker and shared checks.

**When** 2027-01-02

**What** GPUI, GTK and SwiftUI offer Transfer on eligible Teams calls. Search opens only after Hold succeeds. The call window names the held person and the selected work account and warns about voicemail before sending. Cancel keeps the call held. Failure offers retry and Resume. Leave remains available. A successful or uncertain result stays until Close.

**Why** Keeping the choice in the call window leaves the hang-up control in reach. Sharing the target check with the protocol excludes both people in the call and unrelated account types. Checking the peer at confirmation prevents a stale choice from transferring someone else.

**Where** `crates/rv-teams/src/calling/transfer.rs`, `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-core/src/teams_call.rs`, `apps/desktop/crates/rv-core/src/teams_call/picker.rs`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-desktop/src/voice.rs`, `apps/desktop/crates/rv-gpui/src/native_call.rs`, `apps/desktop/crates/rv-gpui/src/native_call/transfer.rs`, `apps/desktop/crates/rv-gtk/src/native_call.rs`, `apps/desktop/crates/rv-gtk/src/native_call/transfer.rs`, `apps/desktop/crates/rv-ffi/src/jitsi_call.rs`, `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift`, `docs/protocol/rocketchat-inventory.json`.

**Tests** `apps/desktop/crates/rv-core/src/teams_call/picker.rs`, `apps/desktop/crates/rv-core/tests/teams_call.rs`.

**Evidence** Directory fixtures cover duplicates, account types and both sides of the call. Simulated calls exercise cancellation, stale peers, failed holds, retry, duplicate submission, acceptance and final outcomes.

**Revisit** Verify caller, held person and recipient behavior with three test accounts, including an unanswered transfer and voicemail.
