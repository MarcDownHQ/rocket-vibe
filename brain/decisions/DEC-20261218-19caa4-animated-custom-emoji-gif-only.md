# DEC-20261218-19caa4 Animated custom emoji are GIF only

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent.

**When** 2026-11-03

**What** Vibez takes animated custom emoji as GIF kept byte for byte (at most 256 px a side, 1 MiB, frames and pixels bounded), re-encodes a PNG or JPEG to PNG and refuses animated WebP; clients still an animated emoji when the system asks for less motion where they can tell (GTK animations off, macOS Reduce motion).

**Why** GIF plays as is in every client (Fresco, the web's img, GTK's frame cache, ImageIO); animated WebP would cost about 3.4 MB more on Android and its own decoding on both desktops, for little gain on images this small.

**Where** `apps/server/src/custom_emojis.rs#decode` `apps/desktop/crates/rv-core/src/animation.rs` `apps/desktop/crates/rv-gtk/src/media.rs` `apps/desktop/macos/Sources/RocketVibe/BodyView.swift` `apps/desktop/macos/Sources/RocketVibe/Media.swift#AnimatedImage`

**Tests** `apps/server/tests/custom_emojis.rs`

**Evidence** Moved from brain/decisions.md, section 'Animated custom emoji are GIF only (2026-11-03)'. GIF decoding dates from commit 44f935a56; the heading dates the decision.

**Revisit** If Android and both desktops gain cheap animated WebP decoding, or custom emoji get larger limits.
