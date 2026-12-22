# DEC-20261219-ba8c0c WhatsApp call outcomes, address hints and bounded retries

**Kind** Rule

**Status** active

**Who** The maintainer requested the upstream discrepancies be resolved. The implementing agent chose the protocol checks and fallbacks.

**When** 2026-12-19

**What** Skip ringing for ended offers. A sibling reject does not dismiss an inbound offer. Use the explicit termination outcome and fence direct declines by generation. Use video receiver reports in idle intervals. Keep LID hints scoped to the direct recipient. Stop media retries at 429 or 507 and respect collection-specific IQ backoff.

**Why** A queued offer can arrive after the call. A device can decline while a sibling still rings. Quota errors and settings holdoffs apply beyond the current host or request.

**Where** `crates/rv-whatsapp/src/client/app_state.rs` `crates/rv-whatsapp/src/download.rs` `crates/rv-whatsapp/src/handlers/call.rs` `crates/rv-whatsapp/src/mediaconn.rs` `crates/rv-whatsapp/src/retry.rs` `crates/rv-whatsapp/src/send/mod.rs` `crates/rv-whatsapp/src/upload.rs` `crates/rv-whatsapp/src/voip/facade.rs` `crates/rv-whatsapp/wacore/src/messages.rs` `crates/rv-whatsapp/wacore/src/stanza/call.rs` `crates/rv-whatsapp/wacore/src/types/call.rs` `crates/rv-whatsapp/wacore/src/voip/engine.rs` `crates/rv-whatsapp/wacore/src/voip/rtcp.rs` `crates/rv-whatsapp/wacore/src/voip/session.rs`

**Tests** `crates/rv-whatsapp/src/client/app_state.rs` `crates/rv-whatsapp/src/download.rs` `crates/rv-whatsapp/src/handlers/call.rs` `crates/rv-whatsapp/src/send/mod.rs` `crates/rv-whatsapp/src/upload.rs` `crates/rv-whatsapp/wacore/src/stanza/call.rs` `crates/rv-whatsapp/wacore/src/voip/engine.rs`

**Evidence** Clean-room comparison with oxidezap/whatsapp-rust at 6ab2443ec5, including 19cc6d9f96 and 8896d13060. Local transport, stanza, media and sync tests cover the changes.

**Revisit** Check a multi-device live call and a paused video stream against the next upstream release.
