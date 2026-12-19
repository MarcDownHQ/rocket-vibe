# DEC-20261218-02dcd3 The web model applies server revisions and membership lifetimes, never older answers

**Kind** Rule

**Status** active

**Who** unknown, implemented in 6eda44807 (model) and 849c2f831 (room receipt hydration).

**When** 2026-10-08

**What** `Model` orders messages by durable server position (beyond JavaScript's safe integers) and applies an update only when its revision is newer: an old history page never resurrects a deleted message, and a private star and a public edit keep their own versions; a room created, joined or opened as a DM is published only after `personalizedRoom` hydrates it with my authenticated read state, keeping newer room and read revisions and checking the account and membership lifetime, so a stale personal-state answer cannot bring a withdrawn room back.

**Why** Answers and live frames arrive out of order across reconnects and tabs; without revision and lifetime checks a slow response would roll back newer state or reopen a room the user just left.

**Where** `apps/web/src/store.ts#Model` `apps/web/src/room-state.ts#personalizedRoom`

**Tests** `apps/web/tests/model.test.ts` `apps/web/tests/room-state.test.ts`

**Evidence** 6eda44807 (2026-10-08); 849c2f831 (2026-10-12) added `room-state.ts`; brain/architecture/web-client.md, 'State and transport'.

**Revisit** If the server's journal starts delivering a total order the client can trust without per-field revisions.
