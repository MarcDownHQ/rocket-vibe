# DEC-20261222-e473d7 A later import pass follows Rocket.Chat, and Vibez's own changes stand

**Kind** Rule

**Status** active

**Who** The maintainer asked for incremental imports (2026-12-22); an agent chose the rules below.

**When** 2026-12-22

**What** Once a room was read to its end, the next pass of `vibez import rocketchat` asks MongoDB only for messages updated since, and brings new messages, edits, pins, added reactions, stars and followers, deletions and reads, published one by one to connected clients. The latest edit wins, reads only move forward and stop before a message read on neither side, and a person who left a room on Vibez is not added again. No push, link preview or workflow runs for what a pass brings.

**Why** A Rocket.Chat server stays in use while its people move, so one import is out of date the same day. Only edits, pins and deletions carry a date on Rocket.Chat; a removed reaction or star does not, and mirroring it would undo reactions made on Vibez.

**Where** `apps/server/src/rocketchat_import/changes.rs` `apps/server/src/rocketchat_import/messages.rs#batch` `apps/server/src/rocketchat_import/rooms.rs#join` `apps/server/src/rocketchat_import/source.rs#now` `apps/server/migrations/0072_rocketchat_import_passes.sql`

**Tests** `apps/server/src/rocketchat_import/tests.rs`

**Evidence** Checked on a Rocket.Chat 8.9.0 server: `setPinnedByIdAndUserId` dates an unpin in `pinnedAt` as well, and `rocketchat__trash` expires after 30 days.

**Revisit** If both servers must stay in step for good (a bridge, both ways), or when Rocket.Chat dates reactions.
