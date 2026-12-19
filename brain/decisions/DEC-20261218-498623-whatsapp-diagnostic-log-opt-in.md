# DEC-20261218-498623 The WhatsApp diagnostic log is opt-in and carries no content

**Kind** Rule

**Status** active

**Who** Unknown who decided, implemented in f4bb90d73.

**When** 2026-10-24

**What** The WhatsApp engine writes a diagnostic log only when `RV_WHATSAPP_LOG=<file>` names a file; it records connection states, event kinds and errors at information level, never a message's text, a key or a QR, and is off by default.

**Why** A linked device holds the account's keys and conversations, so a log shared to debug a live problem must be safe to hand over.

**Where** `crates/rv-whatsapp/engine/src/diagnostics.rs#from_env`

**Tests** `.github/workflows/rv-whatsapp.yml`

**Evidence** Commit f4bb90d73. No dedicated test: rv-whatsapp.yml builds and lints the engine. No legacy decision entry.

**Revisit** If a problem cannot be diagnosed without content, which would need an explicit per-session consent.
