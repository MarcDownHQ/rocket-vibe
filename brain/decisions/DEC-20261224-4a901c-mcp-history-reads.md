# DEC-20261224-4a901c MCP reads run beside the app, over a copy of its store

**Kind** ADR

**Status** active

**Who** The maintainer required reads that work while the app is open, date ranges, a listing across rooms, older history from the server and no silent omission, with one outbox per profile, no read marks, presence or sends from a read, no credential interference and no migration of the app's store. The agent chose the design and its limits.

**When** 2026-12-24

**What** Every read tool goes through one `Reader` per account. It takes no profile lock and opens no session, socket or outbox. It copies the account's store into memory with SQLite's backup from a read-only connection and migrates only the copy. Messages of a range come from the server through the same provider code the app reads with. The app's own copy is only a fallback, and an answer that used it says so. Teams access is renewed in memory and the rotated refresh token is never saved. Vibez uses the saved session token and never renews it. WhatsApp is read from the state file the app saved, without its device keys, because a linked device has one connection. A walk is resumed from an opaque cursor bound to the account and the arguments, with its end pinned at the first page. A page starts no request after 18 seconds and waits for none after 26. A place that stalls three calls in a row becomes a gap. `complete` is true only when the walk ended without a gap on any page. Only `send_message` takes the exclusive lock and opens a session.

**Why** A read needs neither an outbox nor a connection, so what made two processes dangerous can be left out of it instead of being locked. The store keeps at most 500 messages per room and only those the app received, so it cannot answer a date range alone. An empty list is read as "nothing was written", so whatever could not be read has to be named in the answer.

**Where** `apps/desktop/crates/rv-core/Cargo.toml`, `apps/desktop/crates/rv-core/src/lib.rs`, `crates/rv-whatsapp/engine/src/lib.rs`, `apps/desktop/crates/rv-core/src/reader.rs#Reader`, `apps/desktop/crates/rv-core/src/reader/source.rs#Source`, `apps/desktop/crates/rv-core/src/reader/walk.rs#gives_up`, `apps/desktop/crates/rv-core/src/session.rs#engine`, `apps/desktop/crates/rv-core/src/store.rs#memory_copy`, `apps/desktop/crates/rv-core/src/native/store.rs#copy_of`, `apps/desktop/crates/rv-core/src/sync.rs#range_page`, `apps/desktop/crates/rv-core/src/mattermost/sync.rs#range_page`, `apps/desktop/crates/rv-core/src/slack/sync.rs#range_page`, `apps/desktop/crates/rv-core/src/slack/threads.rs#answered_since`, `apps/desktop/crates/rv-core/src/teams/sync.rs#range_page`, `apps/desktop/crates/rv-core/src/whatsapp.rs#saved`, `crates/rv-teams/src/auth.rs#detached`, `crates/rv-whatsapp/engine/src/vault.rs#peek`, `crates/rv-whatsapp/engine/src/engine.rs#saved_frames`, `apps/desktop/crates/rv-desktop/src/mcp/chat.rs#BUDGET`, `apps/desktop/crates/rv-desktop/src/mcp/tools.rs#instant`.

**Tests** `apps/desktop/crates/rv-core/tests/reader.rs`, `apps/desktop/crates/rv-core/src/reader.rs#a_refusal_is_told_apart_from_a_lost_connection_and_a_rate_limit`, `apps/desktop/tests/mcp.py#running_app`, `apps/desktop/scripts/mcp-smoke.sh`.

**Evidence** [Rocket.Chat history and threads](../architecture/rocket-chat-facts.md), [SQLite online backup](https://www.sqlite.org/backup.html), [the MCP server](DEC-20261220-3261e5-local-mcp.md) and [its tools](../features/local-mcp.md).

**Revisit** When sending has to work beside the app, when WhatsApp history older than the saved state is needed, or when a provider offers one query for all rooms by date.

**Alternatives** Asking the running app would need a listener and its own authentication, and would fail once the app is closed. Reading the store alone would be limited to what the app kept. A full session without the lock would bring a second outbox, presence and token refresh.

**Consequences** A wide range costs requests of the same account, so a rate-limited server can take several calls to walk. A read shares the server's rate limit with the app. WhatsApp answers stop at what the app saved. Sending still needs the app closed.
