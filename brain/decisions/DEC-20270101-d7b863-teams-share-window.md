# DEC-20270101-d7b863 Teams share window

**Kind** Rule

**Status** active

**Who** The maintainer requested two-way Teams screen sharing. The implementing agent chose the window controls and lifetime.

**When** 2027-01-01

**What** Offer one movable, resizable viewer for the current remote Teams presenter on desktop. Keep the stage and call controls in place. Let the viewer zoom and pan independently. Close it when the presenter stops or changes, or the call ends.

**Why** Someone reading a presentation on another monitor can still see the meeting. Closing the viewer must leave the call alone, and a new presenter should not appear there without a new choice.

**Where** `apps/desktop/crates/rv-gpui/src/call_full.rs`, `apps/desktop/crates/rv-gpui/src/call_parts.rs`, `apps/desktop/crates/rv-gtk/src/chat_voice.rs`, `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-desktop/src/voice.rs`.

**Tests** `apps/desktop/crates/rv-desktop/src/voice.rs` covers cameras, local previews, takeover, stopping and call end.

**Evidence** The call stage already selects the first remote participant sharing a screen. The viewer uses the same identity and reads the existing frames.

**Revisit** If Teams permits several simultaneous presentations, bind the viewer to a selected presentation.
