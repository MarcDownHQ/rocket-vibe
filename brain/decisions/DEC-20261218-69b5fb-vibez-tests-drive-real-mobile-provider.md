# DEC-20261218-69b5fb Vibez server tests drive the real mobile provider

**Kind** Rule

**Status** active

**Who** unknown, implemented in 7a3fa5b4d and extended feature by feature.

**When** 2026-09-30

**What** End-to-end coverage of the Vibez server runs the actual mobile provider code (`apps/mobile/providers/vibez/transport.ts`, its store and the app's SQLite migrations) under Node against a live test server and PostgreSQL: the server's Rust integration tests spawn the `scripts/native-*-smoke.ts` and `scripts/native-*-peer.ts` scripts, and `scripts/native-desktop-peer.ts` plays the mobile side opposite the GTK app in the pilot bench.

**Why** A mock client would only prove the server agrees with the mock; driving the shipped provider catches a contract break between server and app in the server's own gate, before any app release.

**Where** `scripts/native-*-smoke.ts` `scripts/native-*-peer.ts`

**Tests** `apps/server/tests/native_client.rs` `apps/server/tests/files.rs` `apps/server/tests/factors.rs` `apps/server/tests/profiles.rs` `apps/server/tests/room_reads.rs` `apps/server/tests/room_details.rs` `apps/server/tests/integration_cards.rs` `apps/server/tests/server.rs` `.github/workflows/native-server.yml` (installs the mobile dependencies so these tests can run)

**Evidence** `scripts/native-client-smoke.ts` arrives with the server in 7a3fa5b4d (2026-09-30); `.github/workflows/native-server.yml` states "The server's tests drive the actual mobile provider (scripts/native-*.ts)". Who chose the approach is not recorded.

**Revisit** If the mobile provider moves out of `apps/mobile` (the scripts' imports follow it), or if server CI must stop depending on the mobile npm install.
