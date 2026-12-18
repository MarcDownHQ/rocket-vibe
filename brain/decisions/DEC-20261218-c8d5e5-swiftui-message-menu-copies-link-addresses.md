# DEC-20261218-c8d5e5 The SwiftUI message menu offers to copy each link's address

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent in f3e147780.

**When** 2026-10-25

**What** A SwiftUI message row's context menu lists the addresses the message's text links to, in order and once each, leaving out mentions and room links, and copies the one chosen.

**Why** The row's own context menu replaces the text view's, so without these entries a link in a message could be opened but its address never copied on macOS.

**Where** `apps/desktop/macos/Sources/RocketVibeKit/BodyLinks.swift#linkAddresses` `apps/desktop/macos/Sources/RocketVibe/RoomView.swift`

**Tests** `apps/desktop/macos/Tests/RocketVibeKitTests/BodyLinksTests.swift` (order, once each, mentions and room links left out)

**Evidence** Commit f3e147780 (2026-10-25, "the message menu copies the address of each link"); the reason is the doc comment of `linkAddresses`.

**Revisit** If SwiftUI rows keep the text view's own context menu.
