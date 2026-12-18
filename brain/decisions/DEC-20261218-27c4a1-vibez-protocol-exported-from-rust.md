# DEC-20261218-27c4a1 The Vibez wire contract is exported from the Rust protocol crate

**Kind** Rule

**Status** active

**Who** unknown, implemented in 7a3fa5b4d when the native server was bootstrapped.

**When** 2026-09-30

**What** The Rust types of `crates/rv-protocol` are the single source of the Vibez protocol v1: `export-schema` writes `docs/protocol/v1.schema.json`, `scripts/generate-native-protocol.mjs` turns that schema into the mobile provider's TypeScript types, and `docs/protocol/v1.fixture.json` holds the sample frames every client decodes; the server gate fails when the committed schema or the generated types differ from what the crate produces.

**Why** The server, the GTK and SwiftUI cores, the web client and the mobile provider all speak the same frames; hand-written copies per client would drift silently, while a generated chain with a drift check turns a wire change into a failing gate in the same branch.

**Where** `crates/rv-protocol/src/bin/export-schema.rs` `docs/protocol/v1.schema.json` `scripts/generate-native-protocol.mjs` `apps/mobile/providers/vibez/protocol.generated.ts` `docs/protocol/v1.fixture.json` `crates/rv-protocol/Cargo.toml`

**Tests** `apps/server/scripts/check.sh` diffs the exported schema and runs the TypeScript generator in check mode; `.github/workflows/native-server.yml` runs that gate `crates/rv-protocol/tests/contract.rs` decodes the committed fixture

**Evidence** Schema, generator, generated types and fixture all arrive in 7a3fa5b4d (2026-09-30, "bootstrap native Rust messaging and protocol"); `docs/protocol/` describes the protocol. Who chose the generated chain is not recorded.

**Revisit** When a protocol v2 is opened, or if a client that cannot consume the generated types (another language) joins.
