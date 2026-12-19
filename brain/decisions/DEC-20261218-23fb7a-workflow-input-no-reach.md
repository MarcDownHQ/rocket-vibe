# DEC-20261218-23fb7a A workflow relays people's words, not their reach

**Kind** Rule

**Status** active

**Who** The review of the workflows branch decided.

**When** 2026-10-09

**What** Template values taken from people never carry `@all` or `@here` into a message and are percent-encoded in a URL; HTTP steps reach ports 80 and 443 only and never go through a proxy; administrators overseeing a workflow see its header values hidden.

**Why** Whoever triggers a workflow must not ping a room or redirect a request through the owner's bot; a public address of the server's own host would otherwise expose services a firewall keeps out; header values are the owner's credentials elsewhere.

**Where** `apps/server/src/workflows/template.rs#quiet_room_mentions`; `apps/server/src/workflows/template.rs#render_url`; `apps/server/src/workflows/engine.rs#call`; `apps/server/src/workflows.rs#HIDDEN`.

**Tests** `apps/server/tests/workflows.rs` (administrators_never_read_credentials_and_a_deleted_bot_stops_its_workflows).

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Added in 74ca289b6.

**Revisit** If workflows need to call internal services on other ports.
