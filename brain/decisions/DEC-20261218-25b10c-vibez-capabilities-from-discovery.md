# DEC-20261218-25b10c Vibez features are enabled by discovery, not by the contract

**Kind** Rule

**Status** active

**Who** Unknown who chose it; implemented by an agent (commit 4da5cbea8).

**When** 2026-10-01

**What** Clients enable a Vibez feature only when `/.well-known/vibez` announces its capability; every capability added after v1 is `#[serde(default)]` so an older server reads as "not supported", and declaring a DTO in `rv-protocol` (the J0 parity contracts) never by itself enables an endpoint or a client feature.

**Why** One protocol version serves servers of different ages and configurations (no objects directory, no FCM, no LiveKit), so presence of a type cannot mean presence of the feature.

**Where** `crates/rv-protocol/src/lib.rs#Capabilities` `crates/rv-protocol/src/parity.rs`

**Tests** `crates/rv-protocol/tests/contract.rs` (encrypted_room_metadata_is_optional_on_old_servers_and_contains_no_private_state) `apps/server/tests/server.rs`

**Evidence** Commit 4da5cbea8 ("define parity contracts and shared rendering corpus"). brain/architecture/shared-crates.md, rv-protocol; brain/architecture/server.md, HTTP (Discovery).

**Revisit** When protocol v2 is cut and old capabilities can become mandatory.
