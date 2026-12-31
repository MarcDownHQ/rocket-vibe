# DEC-20261231-cbc318 Linux composer paste

**Kind** Rule

**Status** active

**Who** The maintainer required system emoji insertion to work in the desktop app. The agent chose the focus rule.

**When** 2026-12-31

**What** On Linux, when the chat window itself has focus, Shift+Insert focuses the visible room or thread editor and invokes its normal paste action. Leave focused controls, dialogs, popovers and unavailable editors alone.

**Why** A click in the message history takes focus out of the editor. A system picker can then deliver a paste shortcut to the window with no field to handle it. Reusing the editor action preserves the selection and file handling without observing the clipboard in the background.

**Where** `apps/desktop/crates/rv-gpui/src/keys.rs#shortcut`, `apps/desktop/crates/rv-gpui/src/window.rs#paste_into_composer`

**Tests** `apps/desktop/tests/ui/check_clipboard.py`

**Evidence** In a nested Hyprland session the Omarchy picker delivered Shift+Insert with a live Wayland clipboard offer. After a click in the history the app never requested the text. With the editor focused the same picker inserted the emoji.

**Revisit** If a room and thread can show editors at the same time, choose between them by the last editing location.
