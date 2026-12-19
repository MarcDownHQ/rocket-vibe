# DEC-20261218-163a71 Room members, roles and photo are managed from the information dialog as rights allow

**Kind** Rule

**Status** active

**Who** unknown, implemented in f3f49cd2e (members) and ac7391e90 (room photo).

**When** 2026-10-11

**What** A Rocket.Chat channel's or group's information dialog lists its members as the server returns them (owners and moderators first, searched by the server, 50 more a page), not live and never stored; giving or taking a room role, removing a person and changing the room's photo are offered only when the user's room rights allow them, and a refusal is shown in rv-core's words with the list unchanged.

**Why** Role changes are not idempotent and answer `error-not-allowed` without the right (probed on 8.5.1, 2026-10-10), so offering only what the user may do avoids refusals; reading the list on demand avoids keeping a roster in sync for rooms of any size.

**Where** `apps/desktop/crates/rv-gtk/src/details/members.rs` `apps/desktop/crates/rv-gtk/src/details/room_avatar.rs` `apps/desktop/crates/rv-ffi/src/room_members.rs` `apps/desktop/crates/rv-core/src/members.rs` `apps/desktop/macos/Sources/RocketVibe/Members.swift`

**Tests** `apps/desktop/crates/rv-core/tests/members.rs`

**Evidence** Commits f3f49cd2e (2026-10-11, room members, roles and settings on Rocket.Chat) and ac7391e90 (2026-10-11, channel images). brain/architecture/rocket-chat-facts.md fact "Room members" (probed 2026-10-10). The room photo control has no dedicated test.

**Revisit** If Mattermost or kChat member management is added, or the server starts pushing membership changes live.
