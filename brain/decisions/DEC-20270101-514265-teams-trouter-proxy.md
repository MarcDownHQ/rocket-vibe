# DEC-20270101-514265 Use the Teams HTTP proxy for desktop Trouter sockets

**Kind** Rule

**Status** active

**Who** The maintainer requested reliable Teams calls. The implementing agent chose to reuse the Teams HTTP client for the WebSocket upgrade.

**When** 2027-01-01

**What** Both desktop Trouter registrations open their WebSocket through the same HTTP/1.1 client as allocation and the handshake. Apply that client's proxy selection and bypass rules, with no redirects or fallback to a direct connection. Keep the 15 second upgrade deadline and the connected peer for route checks. Only a 401 or 403 from the origin requests a new Skype token.

**Why** Chat carries callbacks for calls we place. The other socket carries incoming calls. On a network requiring a proxy, opening either directly could leave the account signed in without calls reaching it.

**Where** `crates/rv-teams/Cargo.toml`, `crates/rv-teams/Cargo.lock`, `crates/rv-teams/src/client.rs`, `crates/rv-teams/src/live.rs`, `crates/rv-teams/src/live/transport.rs`. The generated list in `docs/protocol/rocketchat-inventory.json` includes the new module.

**Tests** `crates/rv-teams/src/live/transport.rs` exercises proxy and bypass paths, the first frame and peer address, invalid upgrades, redirects, refusal and tunnel setup. `apps/desktop/crates/rv-core/tests/teams_socket.rs` covers both registrations and their replacement.

**Evidence** Local HTTP fixtures exercise an upgrade through a proxy and a direct exception. A proxy refusing CONNECT sees no Skype token. No live Teams proxy was used.

**Revisit** If an organization requires automatic configuration scripts or proxy authentication beyond the HTTP client's support. The media path is separate.
