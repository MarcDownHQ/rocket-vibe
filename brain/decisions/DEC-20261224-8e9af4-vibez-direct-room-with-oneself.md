# DEC-20261224-8e9af4 A Vibez account can have a direct room with itself

**Kind** Rule

**Status** active

**Who** The maintainer required self direct messages on Vibez and in the Rocket.Chat import (2026-12-24); an agent chose the representation and the conversion rule.

**When** 2026-12-24

**What** `POST /direct-messages` with one's own id opens a direct room with one member, unique through `direct_pair` holding the id twice. The live state names the reader as its `direct_peer`; a missing peer still means a disabled person. The import recognises a self DM by one distinct person in the source room's `uids`. The next pass converts one imported earlier as a private room in place, only while its person is still alone in it and it is not encrypted. An empty self DM opened on Vibez since gives way; one in use stops the conversion, both rooms stay and the report says so.

**Why** Rocket.Chat people keep notes in a DM with themselves, and a private room named after them does not read as one. Naming oneself as the peer lets every client, older ones included, draw it without a new field. One imported member alone can also be a pair whose other half was left out. Merging two histories would renumber messages that reads and threads refer to.

**Where** `apps/server/src/store.rs#direct` `apps/server/src/live.rs#state` `apps/server/src/admin.rs` `apps/server/src/rocketchat_import/rooms.rs` `apps/web/src/new-conversation.ts` `apps/desktop/crates/rv-core/src/native.rs#spotlight` `apps/mobile/app/search.tsx`

**Tests** `apps/server/src/live.rs` `apps/server/src/rocketchat_import/tests.rs` `apps/web/tests/shell-parity.mjs`

**Evidence** Three such rooms found on a live import, each `t: "d"` with one uid. The conversion ran on disposable databases only.

**Revisit** If direct rooms gain more than two people, or the import has to merge two histories.
