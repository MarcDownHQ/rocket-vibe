# DEC-20261231-8a3647 The WhatsApp engine is rewritten strictly clean room

**Kind** ADR

**Status** active

**Who** The maintainer asked for a clean reimplementation and chose the strict clean room over a rewrite that may consult whatsapp-rust (2026-12-31). The planning agent chose the build beside the vendored tree, the order, the isolation rules, the freeze and the state handover.

**When** 2026-12-31

**What** WhatsApp moves to `crates/rv-wa`, an engine of our own written only from whatspec's extracted data, public specifications and traffic observed on our own accounts, by agents that never open whatsapp-rust, whatsmeow, Baileys or any other client's source, nor our code and pages derived from them. It is built beside `crates/rv-whatsapp` and replaces it whole at the engine's JSON protocol, never module by module inside the vendored client. Until then the apps ship the vendored MIT parts of whatsapp-rust, frozen: only a fix that keeps WhatsApp working, or a security fix, goes in, and no feature. Of today's code only `crates/rv-signal` already meets the rule. The plan is [whatsapp-clean-room.md](../architecture/whatsapp-clean-room.md).

**Why** The maintainer wants an engine that is ours, not a modified copy of someone else's, although the licence of the vendored parts allows them. Code fitted into the vendored client has to take its interfaces, as the settings sync and `wacore::signal` did, which a strict clean room cannot accept.

**Where** `crates/rv-whatsapp/src/**` `crates/rv-whatsapp/wacore/**` `crates/rv-whatsapp/storages/**` `crates/rv-whatsapp/waproto/**` `crates/rv-whatsapp/transports/**` `crates/rv-whatsapp/http_clients/**` `crates/rv-whatsapp/Cargo.toml` `crates/rv-whatsapp/Cargo.lock` `crates/rv-whatsapp/LICENSE` `crates/rv-whatsapp/deny.toml` `crates/rv-whatsapp/clippy.toml` `crates/rv-whatsapp/.gitattributes` `crates/rv-whatsapp/.gitignore` `crates/rv-whatsapp/engine/licenses.sh` `.github/workflows/desktop-whatsapp.yml` (licence notice of the engine's linked crates per platform); `apps/mobile/app/licenses.tsx` `crates/rv-whatsapp/README.md` `crates/rv-whatsapp/VENDOR.md`

**Tests** `crates/rv-whatsapp/tests/**` `.github/workflows/rv-whatsapp.yml`

**Evidence** At 4fda39a10, 500 of the 700 Rust files of `crates/rv-whatsapp` are byte-identical to the vendoring commit 446a139ac. Commits 975776dd0 and ba9ce10d8 say the settings sync kept the interface the vendored client calls and the Signal adapter was written from the engine's own code and tests.

**Revisit** If calls cannot be built from the allowed sources (the plan's calls gate), if whatspec stops being published or changes licence, or if WhatsApp breaks the frozen engine in a way a small fix cannot repair.

**Alternatives** Keep the vendored tree and reshape it; rewrite with whatsapp-rust as a reference, faster but bound to its notice wherever the result stays close; clean-room modules plugged one at a time into the vendored client.

**Consequences** Two engines exist until the switch and only the vendored one ships. Work done by agents that read the vendored tree cannot be reused without an audit. Calls are the least certain part, their audio codec having no public specification known to us. `crates/rv-whatsapp` and its notice go when the new engine reaches parity.

**Supersedes** DEC-20261218-bcfd66
