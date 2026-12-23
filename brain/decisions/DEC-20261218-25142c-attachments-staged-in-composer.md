# DEC-20261218-25142c Attachments wait in the composer and leave with the typed text

**Kind** Rule

**Status** active

**Who** unknown, implemented in 28e0d627c and a8037cc79.

**When** 2026-09-29

**What** Files picked, dropped or pasted are staged in the composer as chips (thumbnail, name, type, size, remove, preview) with an image-quality choice, and are queued for upload only when the message is sent, the typed text becoming their caption; a reduced image is at most 1920 px a side as JPEG and only when that is smaller, GTK laying transparency on white first; a pasted picture travels as PNG; Enter sends, Shift+Enter breaks the line, and the field grows to 160 px then scrolls.

**Why** Sending a file the moment it is dropped gives no chance to undo a wrong pick or to add a caption, and uploads are hard to take back once confirmed (see DEC-20261218-5deff5). JPEG has no alpha: from a picture that has one, gdk-pixbuf over glycin 2.2 writes grayscale and over glycin 2.1 refuses, which sent the original (issue #9).

**Where** `apps/desktop/crates/rv-gtk/src/attach.rs` `apps/desktop/crates/rv-gtk/src/staged.rs` `apps/desktop/crates/rv-gtk/src/composer.rs` `apps/web/src/staged.ts#stagedChip` `apps/web/src/staged.ts#reducedImage` `apps/desktop/macos/Sources/RocketVibe/Composer.swift`

**Tests** `apps/desktop/crates/rv-gtk/src/attach.rs` `apps/desktop/crates/rv-gtk/src/smoke/native_files.rs`

**Evidence** Commits 28e0d627c (2026-09-24, attach by chooser, drop or paste), a8037cc79 (2026-09-29, attachments wait in the composer), f65a12f59 (composer split). The native files smoke drives selection and progress; there is no unit test of the staging rules.

**Revisit** If users ask for files to send immediately, or the upload queue gains a cancel window.
