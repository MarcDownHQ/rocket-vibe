# DEC-20261218-884aa7 Teams signs in with a device code as Microsoft's own app

**Kind** ADR

**Status** active

**Supersedes** DEC-20261218-e0f81c

**Who** Unknown who chose; the maintainer had no Entra registration. Implemented in 608deed64 (desktop) and 8c2835487 (mobile).

**When** 2026-10-21

**What** Teams accounts sign in with an OAuth device code on the organizations endpoint, using the public client id of Microsoft's Teams desktop and mobile apps (the one Microsoft's own device-code sign-in uses). The account keeps only the tenant id and the rotating refresh token; access and Skype tokens stay in memory. This replaced the browser-import preview, its helper and its pairing in every app.

**Why** The browser import needed a developer computer, could not refresh and stored nothing. A device code needs no browser of the app's own and works the same on a phone and a desktop, but needs a public client: the Teams web client is confidential and refused (AADSTS7000218).

**Alternatives** An Entra registration of our own (none available); the browser import from an owned browser (developer computer only, no refresh); the Teams web client id (confidential, refused).

**Consequences** Sign-in depends on Microsoft keeping its own client open to device codes; a tenant that blocks the device-code grant cannot sign in; the refresh token is the account's only secret.

**Where** `crates/rv-teams/src/auth.rs#CLIENT_ID`, `crates/rv-teams/src/auth.rs#device_code`, `crates/rv-teams/src/auth.rs#write_secret`, `packages/provider-teams/src/auth.ts#TEAMS_CLIENT_ID`, `packages/provider-teams/src/auth.ts#deviceCode` `apps/desktop/crates/rv-ffi/src/teams.rs`

**Tests** `crates/rv-teams/src/auth.rs` (unit tests), `packages/provider-teams/src/provider.test.ts`

**Evidence** Moved from brain/decisions.md, section 'Teams signs in with a device code, as Microsoft's own app (2026-10-21)'. The client id was probed live on 2026-10-20. Commits 608deed64 and 8c2835487.

**Revisit** When Microsoft refuses this client id or the device-code grant, or an Entra registration becomes available.
