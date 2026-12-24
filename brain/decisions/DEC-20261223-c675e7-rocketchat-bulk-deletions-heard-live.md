# DEC-20261223-c675e7 Rocket.Chat bulk deletions are heard live

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of a provider audit to be fixed, with a clear placeholder for any message kind the apps cannot render (2026-12-23). The implementing agent chose the rules below.

**When** 2026-12-23

**What** Both apps subscribe to `<rid>/deleteMessageBulk` with the open room's other streams. The ids it names are deleted at once. When it names none, the room's deletions are read again with `chat.syncMessages`, at most 4 rounds of 2 pages on the desktop and the room's ordinary catch-up on Android, and the event's criteria are never applied locally. A provider may read the ids the store holds (`confirmedIds`) before asking the server for a page.

**Why** The criteria leave out whether threads were spared, so applying them could delete messages the server kept. The route is limited to 10 calls a minute, hence the bound; the next opening reads on.

**Where** `apps/desktop/crates/rv-core/src/store.rs` `apps/desktop/crates/rv-core/src/sync.rs` `apps/mobile/db/upserts.ts` `apps/mobile/providers/rocketchat/index.ts` `apps/mobile/providers/rocketchat/translator.ts` `apps/mobile/ui/sync.tsx` `docs/protocol/rocketchat-inventory.json` `docs/protocol/rocketchat-inventory.md` `packages/provider-api/src/provider.ts` `packages/provider-api/src/sync.ts`

**Tests** `apps/desktop/crates/rv-core/tests/sync.rs` `apps/mobile/db/upserts.test.ts` `apps/mobile/providers/rocketchat/translator.test.ts` `packages/provider-api/src/testing.ts`

**Evidence** The event's shape is read in the official mobile client's code. That `chat.syncMessages` returns pruned messages is not probed: prune a room on the bench to check it.

**Revisit** If the probe shows the route leaves pruned messages out.
