# DEC-20261218-86b8f3 The desktop core is proven against real servers by examples that write only where it is safe

**Kind** Rule

**Status** active

**Who** The maintainer set the rule that a change is proven by running it; the implementing agents chose these examples and their write limits.

**When** 2026-10-01

**What** rv-core's examples drive a real session against each server kind without the GTK or SwiftUI shell: the Vibez peer scenarios (`native-smoke`, `native-files-smoke`, `native-reload-peer`) run against the bench server and PostgreSQL, `mattermost-smoke` against the seeded Mattermost bench, `kchat-smoke` against a real kChat account writing only to the DM with oneself, and `teams-probe` against a real tenant read-only.

**Why** Rereading code never run is rereading an intention, and the protocol facts these clients depend on are only known from probing; a smoke that writes only to a self DM or reads only can run on a real account without disturbing anyone.

**Where** `apps/desktop/crates/rv-core/examples/native-smoke.rs` `apps/desktop/crates/rv-core/examples/native-files-smoke.rs` `apps/desktop/crates/rv-core/examples/native-reload-peer.rs` `apps/desktop/crates/rv-core/examples/mattermost-smoke.rs` `apps/desktop/crates/rv-core/examples/kchat-smoke.rs` `apps/desktop/crates/rv-core/examples/teams-probe.rs`

**Tests** `.github/workflows/native-server.yml` builds and runs the Vibez examples against the server; `apps/desktop/scripts/native-smoke.sh` and `apps/desktop/scripts/native-reload-smoke.sh` drive them; the Mattermost, kChat and Teams examples are run by hand.

**Evidence** Added in 997f03fed (native-smoke, 2026-10-01), 21405c9f5 (native-files-smoke), 0881bad94 (native-reload-peer benchmark), b3f7066bb and a8a3b9a81 (Mattermost and kChat, 2026-10-08), a8fb24715 (teams-probe, 2026-10-21). The run-it rule is the maintainer's standing instruction in AGENTS.md.

**Revisit** When a provider gains a bench of its own that CI can start, move its example into a workflow.
