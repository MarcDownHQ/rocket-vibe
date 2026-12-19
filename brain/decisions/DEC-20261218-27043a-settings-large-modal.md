# DEC-20261218-27043a Settings and administration in one large categorised modal

**Kind** Rule

**Status** active

**Who** The maintainer decided.

**When** 2026-10-07

**What** Settings is a dialog of about 85 % of the window (at most 1100 x 800) with clickable categories on the left, closed by a backdrop click, Escape or the close button; administration reuses the same component.

**Why** The former narrow preferences dialog stacked a second dialog for security, encryption and devices; one place for everything reads better.

**Where** `apps/desktop/crates/rv-gtk/src/sidebar_dialog.rs`; `apps/desktop/crates/rv-gtk/src/settings.rs`; `apps/web/src/sidebar.ts#sidebarDialog`; `apps/web/src/ui/sidebar.tsx#createSidebar`; `apps/web/src/preferences-controls.ts#accountFence`; `apps/web/src/ui/preferences.tsx#switchControl`.

**Tests** `apps/desktop/crates/rv-gtk/src/smoke/admin.rs`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Recorded in f9b97dc32.

**Revisit** If the categories outgrow one sidebar.
