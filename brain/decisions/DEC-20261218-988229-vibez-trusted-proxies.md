# DEC-20261218-988229 Vibez trusts X-Forwarded-For only from listed proxies

**Kind** Rule

**Status** active

**Who** The 2026-10-10 audit found the flaw; the fix was chosen by the implementing agent.

**When** 2026-10-10

**What** `VIBEZ_TRUSTED_PROXIES` names the proxy ranges; from those peers the client is the right-most hop that is not itself a trusted proxy, and `client_address::resolve` rewrites `ConnectInfo` before any handler; empty trusts nobody; the Compose file trusts loopback and private ranges.

**Why** Behind Caddy every TCP peer was the proxy, so the per-address login limit was one bucket for the whole instance and about thirty failed logins locked everyone out; the left of the header is forgeable.

**Where** `apps/server/src/client_address.rs#resolve`; `apps/server/src/client_address.rs#client`; `apps/server/src/main.rs#VIBEZ_TRUSTED_PROXIES`; `docker/compose.vibez.yml`.

**Tests** `apps/server/src/client_address.rs` unit tests (trusted_proxy_names_the_right_most_untrusted_hop, untrusted_peer_cannot_name_a_client).

**Evidence** Moved from brain/decisions.md, section 'Product scope'. Recorded in 1ba4c5e10.

**Revisit** If the server is deployed behind a proxy that uses the Forwarded header instead.
