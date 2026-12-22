# DEC-20261218-74c0f4 Rename the server to Vibez without aliases

**Kind** ADR

**Status** active

**Who** The maintainer chose the name (vibe-themed, distinct from the client apps). Who chose to drop every alias is not recorded; implemented in 71677b99b, a002275c6 and 5da9a7563.

**When** 2026-10-14

**What** The project's server, formerly the RocketVibe server (rv-server, image rocketvibe-server), is renamed Vibez everywhere with no alias: binary and crate vibez, image ghcr.io/marcdownhq/vibez, discovery at /.well-known/vibez with product vibez, VIBEZ_* settings, the stored account kind vibez in every app, and every E2EE domain-separation string vibez-*-v1. The client apps keep their RocketVibe identity (app names, bundle and package ids, rocketvibe:// links, rv-* crates), as do the mobile keystore and WhatsApp aliases, which belong to the app.

**Why** No Vibez instance ran in the wild, so aliases would only have carried dead names into every protocol and store; the name separates the server from the client apps.

**Alternatives** Rename the product but keep the old account kind and domain strings as accepted aliases.

**Consequences** Accounts saved under the old kind are added again by hand; signatures and sealed stores made under the old domains stop verifying, so a server's E2EE state starts over; a browser starts from an empty store. Any later change of a domain string now needs a migration.

**Where** `apps/server/src/http.rs#discovery`, `packages/provider-api/src/provider.ts#ProviderKind`, `crates/rv-crypto-public/src/enrollment.rs#REQUEST_DOMAIN`, `crates/rv-crypto-public/src/archive.rs#DOMAIN`, `apps/desktop/crates/rv-core/src/native.rs`

**Tests** `apps/mobile/providers/vibez/auth.test.ts` (discovery route), `apps/desktop/crates/rv-core/tests/native.rs`

**Evidence** Moved from brain/decisions.md, section 'The server is Vibez (2026-10-14)'. Commits 71677b99b (discovery route and product on the wire), a002275c6 (server config, deployment and texts), 5da9a7563 (web client).

**Revisit** Before renaming any wire name or domain string again: instances now run, so it needs a migration.
