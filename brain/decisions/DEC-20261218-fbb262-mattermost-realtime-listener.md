# DEC-20261218-fbb262 Mattermost and kChat real time sit behind one Listener

**Kind** Rule

**Status** active

**Who** Imposed by the servers: kChat replaced Mattermost's WebSocket with the Pusher protocol; implemented in e3d3f3fc7 (mobile) and cbb567a45 (desktop); who chose the desktop actor design is not recorded.

**When** 2026-10-08

**What** Mattermost real time is `/api/v4/websocket` with the token sent in an `authentication_challenge` action, a `ping` action as liveness probe and every event of the account pushed with nothing to subscribe per room; kChat's is the Pusher protocol on Infomaniak's websocket (`wss://<WebsocketURL>/app/kchat-key`), each channel authorized by the team server's `POST <team>/broadcasting/auth` before `pusher:subscribe`; both sit behind one listener (mobile `Listener`, desktop one actor task per account that owns the socket while its handle only sends commands), so the rest of the driver sees Mattermost event names and data either way.

**Why** A token in the URL is refused by Mattermost, and kChat does not serve Mattermost's socket at all (read in Infomaniak's open-source clients, no public spec); one listener contract keeps one translator, sync path and live layer for both, and a single owner task keeps reconnects and sends from racing.

**Where** `apps/mobile/providers/mattermost/socket.ts#MmSocket` `apps/mobile/providers/mattermost/pusher.ts#KchatPusher` `apps/desktop/crates/rv-core/src/mattermost/socket.rs#LiveHandle` `apps/desktop/crates/rv-core/src/mattermost/socket.rs#Dialect` `apps/desktop/crates/rv-core/src/mattermost/pusher.rs#channels`

**Tests** `apps/mobile/providers/mattermost/socket.test.ts` `apps/desktop/crates/rv-core/src/mattermost/socket.rs` `apps/desktop/crates/rv-core/src/mattermost/pusher.rs` (inline unit tests) `apps/desktop/crates/rv-core/tests/mattermost.rs`

**Evidence** Commits e3d3f3fc7 (mobile) and cbb567a45 (desktop), 2026-10-08; protocol probed on the 11.11 bench and on a real kChat account on 2026-10-08 (standing instructions, 'Mattermost and kChat facts'; docs/MATTERMOST.md). The mobile Pusher listener has no dedicated unit test.

**Revisit** If kChat exposes Mattermost's websocket again, Infomaniak publishes a spec, or Pusher's protocol version changes.
