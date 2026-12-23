# DEC-20261223-ccf79b A Teams send that was put off or lost goes again by itself, after a look

**Kind** Rule

**Status** active

**Who** The maintainer asked for every finding of the Teams audit to be fixed (2026-12-23); an agent chose the rules below.

**When** 2026-12-23

**What** A Teams message answered 429, 5xx or nothing stays pending and its queue runs again after 2, 5, 15 then 30 seconds, or later when Microsoft asks for more. Before each new `POST` the conversation is searched for the client id; found, the row is delivered. After four lost sends the row is shown as failed with an uncertain delivery, and Retry stays the person's choice. A refusal (any other 4xx) fails the row at once. Uploads follow the same waits, and look for the file's message before posting it again. An edit answered 404 within a minute of the send is tried again.

**Why** A row left pending waited for the next reconnection, so a message could stay unsent on a working connection. Extends DEC-20261218-3bc430 (the marker is looked for before a replay) and relies on DEC-20261223-e95307: a copy the look missed collapses into one row.

**Where** `apps/desktop/crates/rv-core/src/outbox.rs#LOST_SENDS` `apps/desktop/crates/rv-core/src/uploads.rs#OFFLINE_RETRY` `packages/provider-teams/src/later.ts#Later` `packages/provider-teams/src/outbox.ts#LOST_SENDS` `packages/provider-teams/src/uploads.ts`

**Tests** `apps/desktop/crates/rv-core/tests/teams_reliability.rs` `packages/provider-teams/src/reliability.test.ts` `packages/provider-teams/src/provider.test.ts` `packages/provider-teams/src/uploads.test.ts`

**Evidence** Teams stores a message per `POST` of the same client id (probed 2026-12-23, DEC-20261223-e95307). The waits are those the desktop uploads already used; four sends is a default.

**Revisit** If Teams deduplicates on the client id, or duplicates are reported in Teams' own clients.
