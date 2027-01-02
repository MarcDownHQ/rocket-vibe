# DEC-20270102-faf139 Teams share minimize

**Kind** Rule

**Status** active

**Who** The maintainer chose minimization by default for known displays and opt-in for Wayland. The implementing agent chose a checkbox for each share and to bind selection to the visible tab.

**When** 2027-01-02

**What** Ask the desktop to minimize the Teams call window before starting a display share, after takeover confirmation. Allow opting out. Never minimize for a known individual window. For a system picker the choice starts off. Reset the choice for each share.

**Why** Moving the call out of the picture reduces repeated previews. The system picker withholds the source kind. A window manager may ignore the request, and the window can be restored during capture.

**Where** `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-desktop/src/voice.rs`, `apps/desktop/crates/rv-gpui/src/native_call.rs`, `apps/desktop/crates/rv-gpui/src/voice_menu.rs`, `apps/desktop/crates/rv-gpui/src/chat_voice.rs`, `apps/desktop/crates/rv-gtk/src/chat_voice.rs`, `apps/desktop/crates/rv-gtk/src/native_call.rs`, `apps/desktop/macos/Sources/RocketVibe/NativeCallWindow.swift`, `apps/desktop/macos/Sources/RocketVibe/Voice.swift`.

**Tests** `apps/desktop/crates/rv-core/src/voice.rs` checks presenter changes before starting. `apps/desktop/crates/rv-desktop/src/voice.rs` checks the defaults, cancelled capture and successful sharing.

**Evidence** The share list distinguishes displays and windows. A successful empty list defers selection to the system.

**Revisit** If the capture backend gains window exclusion, prefer excluding the call while leaving its controls accessible.
