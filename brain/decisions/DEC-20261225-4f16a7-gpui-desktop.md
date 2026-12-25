# DEC-20261225-4f16a7 The desktop app moves from GTK to GPUI

**Kind** ADR

**Status** active

**Who** The maintainer chose GPUI over GTK and Rune, asked for a full port at parity with GTK as the reference, and accepted that web players open in a small window of their own on Linux and that the SwiftUI app stays as it is. The agent chose the crates, the texture path for video, the helper process for web pages and the shape of the code.

**When** 2026-12-25

**What** A new crate, `apps/desktop/crates/rv-gpui`, draws the desktop app with GPUI (`gpui-kit` 1.1 on `gpui-fast`) for Linux, Windows and macOS, over the same `rv-core` and `rv-desktop` as the GTK app. Until it matches GTK on every parity row, `rv-gtk` keeps shipping and any new GTK feature or fix is ported to it as well; then it replaces `rv-gtk`, which is removed. The SwiftUI app is not touched. Code both apps need without an interface goes to `rv-desktop` or `rv-core`, never copied. Video frames go through one updated texture (`create_dynamic_texture`), in one file. On Linux, pages that need a web engine (video players of other sites, the Slack and Infomaniak sign-ins) open in a small WebKitGTK helper process. Building it needs Rust 1.100.

**Why** GTK on Windows and macOS costs a bundled runtime, theme workarounds and its own input and rendering bugs; its message list sometimes jumps while scrolling. GPUI draws one interface from Rust on the three systems.

**Where** `apps/desktop/crates/rv-gpui`; `apps/desktop/crates/rv-web`; `apps/desktop/Cargo.toml`.

**Tests** `apps/desktop/crates/rv-gpui/src/selection.rs`; `apps/desktop/crates/rv-gpui/src/keys.rs`; `apps/desktop/crates/rv-gpui/src/media.rs`; `apps/desktop/crates/rv-gpui/src/rich.rs`.

**Evidence** Two throwaway prototypes on `rv-core` compared without their names, then measured beside the GTK app on 2026-12-25. Before the port started: 1080p video, a call's tiles and typing (dead keys, compose, Japanese, Chinese and Korean input, spelling underlines) measured on a hidden Wayland screen.

**Revisit** If video or calls miss their frame rate on Windows, or if `gpui-kit` stops being maintained.

**Alternatives** Keep GTK 4 and libadwaita (DEC-20261218-707ff4, which holds for `rv-gtk` until it is removed). Rune: its message list jumped while scrolling in the comparison. SwiftUI everywhere: macOS only.

**Consequences** Two desktop interfaces to keep in step until the last branch of the port. GPUI has no web view, tray, single instance or link registration on Linux: these are ours. The minimum Rust version of the desktop workspace rises.
