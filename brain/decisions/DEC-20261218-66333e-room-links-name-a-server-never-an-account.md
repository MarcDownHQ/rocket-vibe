# DEC-20261218-66333e Room links name a server and a room, never an account or a credential

**Kind** Rule

**Status** active

**Who** unknown, implemented in f1fc5126e and 830dd1b57.

**When** 2026-09-24

**What** A room link is `rocketvibe://room/<rid>?host=<server>` (older `salon/` links still parse) or a Vibez permalink, naming a service, provider and room but never an account id or bearer; opening one prefers the account in use, asks the existing account selector when several match, never picks the first saved session, and a Vibez link is resolved under the reader's current membership so its thread hint cannot send the reader to another room or another root.

**Why** A link is shared with other people and other devices, so it must work for any authorized member and leak nothing; guessing an account or trusting the link's hints would open the wrong account or a room the reader cannot see.

**Where** `apps/desktop/crates/rv-core/src/links.rs#RoomLink` `apps/desktop/crates/rv-core/src/links.rs#native_permalink` `apps/desktop/crates/rv-core/src/native/links.rs#resolve_room_link`

**Tests** `apps/desktop/crates/rv-core/tests/native_room_links.rs` `apps/desktop/crates/rv-core/src/links.rs` inline unit tests; `apps/desktop/macos/Tests/RocketVibeKitTests/RoomLinksTests.swift`

**Evidence** f1fc5126e (parse rocketvibe:// room links, 2026-09-24), 830dd1b57 (native message links, 2026-10-03). The multi-server deep link shape is the expo-router fact in brain/architecture/rocket-chat-facts.md; the mobile allow-list is the separate record "Only room links open the mobile app". Who asked is not recorded.

**Revisit** When links must cross to a server the reader has no account on, decide what the link offers.
