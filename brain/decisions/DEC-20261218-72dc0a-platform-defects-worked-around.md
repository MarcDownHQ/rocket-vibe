# DEC-20261218-72dc0a Toolkit and driver defects are worked around in the app

**Kind** Rule

**Status** active

**Who** unknown, implemented in 6ef2ba79d, 133af3524 and ac5f2edf9.

**When** 2026-09-25

**What** The desktop app works around known platform defects itself rather than asking users to: on Windows standard input and output go to NUL and standard error to a log file so the C runtime does not abort, and a focused text field gives its input method the focus back before it is unrealized; on Linux under NVIDIA's driver, WebKitGTK's DMA-BUF renderer is turned off unless the user set it.

**Why** Each defect broke the app outright (an abort with 0xC0000409, an IME filter left on a freed context, blank sign-in windows) on setups users cannot be expected to change; a value the user set still wins.

**Where** `apps/desktop/crates/rv-gtk/src/windows.rs` `apps/desktop/crates/rv-desktop/src/std_streams.rs` `apps/desktop/crates/rv-gtk/src/focus.rs` `apps/desktop/crates/rv-gtk/src/linux.rs`

**Tests** `apps/desktop/scripts/smoke.sh`

**Evidence** Commits 6ef2ba79d (2026-09-25, std_streams becomes the windows module), 133af3524 (2026-09-30, a focused text field hands its input method back), ac5f2edf9 (2026-10-26, no blank sign-in windows on NVIDIA's driver). No dedicated test; the smoke script launches the app.

**Revisit** When GTK, WebKitGTK or the NVIDIA driver fixes the defect each workaround names.
