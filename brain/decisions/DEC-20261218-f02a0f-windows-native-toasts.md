# DEC-20261218-f02a0f Windows toasts stay native, dressed rather than replaced

**Kind** Rule

**Status** active

**Who** The maintainer chose.

**When** 2026-10-10

**What** Windows notifications are toast XML carrying the author's photo, a header per conversation, the picture, quick reactions and mark as read; the app plays its own sound over a silent toast after checking rv_native::quiet.

**Why** A home-made corner window would lose Do not disturb, the Action Center and replies with the app closed, and GTK 4 cannot place a window; a toast's audio takes only packaged ms-appx or ms-resource files, which an unpackaged app lacks.

**Where** `apps/desktop/crates/rv-native/src/windows_toast.rs`; `apps/desktop/crates/rv-native/src/lib.rs#quiet`.

**Tests** `apps/desktop/crates/rv-native/src/windows_toast.rs` unit tests; `.github/workflows/notification-cards.yml`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Recorded in 4d8d4e1a6.

**Revisit** If the app becomes a packaged (MSIX) app.
