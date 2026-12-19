# DEC-20261218-788828 Catch-up in two stages

**Kind** Rule

**Status** active

**Who** unknown, implemented in 690423dda.

**When** 2026-07-10

**What** Catch-up reads rooms.get and subscriptions.get with updatedSince for every room in two requests, and runs chat.syncMessages only for the displayed room.

**Why** chat.syncMessages handles one room per call, is slow on big rooms and REST is limited to 10 calls a minute, so looping over all rooms on reconnect is ruled out.

**Where** `apps/mobile/lib/catchUp.ts#catchUpGlobal`; `apps/mobile/lib/catchUp.ts#catchUpRoom`; `apps/mobile/ui/openRooms.ts#createOpenRoomsStack`.

**Tests** `apps/mobile/lib/catchUp.test.ts` `apps/mobile/ui/openRooms.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Protocol'. Implemented in 690423dda (2026-07-10); rate limit measured (brain/architecture/rocket-chat-facts.md).

**Revisit** If Rocket.Chat offers a multi-room message delta.
