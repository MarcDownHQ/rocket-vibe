# DEC-20261218-580ce7 A click outside a modal closes it with no action

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-07

**What** Every dialog, alert, confirmation, sheet and overlay in every app closes on a backdrop click or tap exactly like Escape or Cancel, never confirming or running a destructive response: GTK presents dialogs through widgets::present, which attaches close_on_backdrop; Android alerts are cancelable and sheets dismiss on an outside tap; SwiftUI draws modals as overlays with a backdrop.

**Why** People expect a modal to go away when they click beside it, and a dialog that ignores the click reads as frozen; a window-modal alert or sheet on macOS cannot be dismissed that way.

**Where** `apps/desktop/crates/rv-gtk/src/widgets.rs#close_on_backdrop`; `apps/desktop/crates/rv-gtk/src/widgets.rs#present`; `apps/desktop/macos/Sources/RocketVibe/Modals.swift`; `apps/desktop/macos/Sources/RocketVibeKit/Modals.swift`; `apps/web/src/dom.ts#createDialog`; `apps/web/src/ui/dialog.tsx#confirmationContents`; `apps/mobile/ui/alerts.ts#dismissible`; `apps/mobile/ui/hardwareBack.ts#useHardwareBack`.

**Tests** `apps/desktop/macos/Tests/RocketVibeKitTests/ModalsTests.swift`; `apps/desktop/crates/rv-gtk/src/smoke/admin.rs`; `apps/web/tests/gtk-forms.mjs`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Recorded in 446f95851 and AGENTS.md (non-negotiable constraints).

**Revisit** Never, unless the maintainer reverses it.
