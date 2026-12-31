# DEC-20261218-bcfd66 WhatsApp engine vendored from whatsapp-rust's MIT parts

**Kind** ADR

**Status** superseded

**Who** The maintainer first proposed a library of our own written from whatspec, then, on the agent's advice about its cost, chose to vendor the non-AGPL parts as a starting point to be rewritten progressively, and accepted the vendored calls code. The provenance audit and the vendoring were done by implementing agents.

**When** 2026-10-23

**What** WhatsApp runs on the MIT-licensed parts of whatsapp-rust (upstream commit d73c3cc1), vendored into `crates/rv-whatsapp` and reshaped to our architecture; its AGPL Signal crate (`wacore/libsignal`) is never vendored, read or ported, the settings sync (`wacore/appstate`, a declared port of MPL-2.0 whatsmeow) is rewritten rather than vendored, and the calls code including the MLow codec is vendored with the rest.

**Why** One Rust engine can run inside the desktop process and link into Android, replacing the Go helper (whatsmeow); upstream's tests keep proving the engine still works and its fixes still apply. A provenance audit found `wacore/libsignal` to be Signal's AGPL-3.0 library copied in despite the crate's MIT label, so only the parts that are genuinely MIT may enter the repository.

**Where** `crates/rv-whatsapp/src/**` `crates/rv-whatsapp/wacore/**` `crates/rv-whatsapp/storages/**` `crates/rv-whatsapp/waproto/**` `crates/rv-whatsapp/transports/**` `crates/rv-whatsapp/http_clients/**` `crates/rv-whatsapp/Cargo.toml` `crates/rv-whatsapp/Cargo.lock` `crates/rv-whatsapp/LICENSE` `crates/rv-whatsapp/deny.toml` `crates/rv-whatsapp/clippy.toml` `crates/rv-whatsapp/.gitattributes` `crates/rv-whatsapp/.gitignore` `crates/rv-whatsapp/engine/licenses.sh` `.github/workflows/desktop-whatsapp.yml` (licence notice of the engine's linked crates per platform); `apps/mobile/app/licenses.tsx`

**Tests** `crates/rv-whatsapp/tests/**` `.github/workflows/rv-whatsapp.yml`

**Evidence** Moved from brain/decisions.md, section 'WhatsApp in Rust: whatsapp-rust vendored, our own Signal (2026-10-23)'. Commit 446a139ac vendors whatsapp-rust d73c3cc1, MIT parts only. Provenance notes in `crates/rv-whatsapp/VENDOR.md`.

**Revisit** When upstream whatsapp-rust relicenses or replaces its Signal crate, or a vendored module turns out to derive from a non-MIT source.

**Alternatives** Keep the Go helper (whatsmeow) as a subprocess; vendor whatsapp-rust whole, AGPL Signal crate included; write a WhatsApp client from scratch, set aside as the starting point because of its cost, not rejected as the goal.

**Consequences** WhatsApp state is new and the Go helper's sealed SQLite cannot be read, so every existing account links again once. whatsapp-rust sends a group read receipt even when the privacy setting sends none, as WhatsApp's own apps do (the Go engine sent `read-self`). The MLow codec was reverse-engineered from WhatsApp's WebAssembly, a risk the maintainer judged equal to the unofficial protocols already used. Until 2026-12-31 this record said only that the tree would be "reshaped" and listed a client of our own as a plain alternative, so the intended rewrite was never planned and later work brought in more of upstream instead.
