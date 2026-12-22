# DEC-20261218-fb239c Admin rights open no private content

**Kind** Rule

**Status** active

**Who** unknown, implemented with the Vibez administration API and recorded in f9b97dc32.

**When** 2026-10-07

**What** On Vibez an administrator reads a message's text only through an open report, may delete only a reported message, and cannot receive reports of private (E2EE) messages; the admin room list shows counts, never conversations.

**Why** Administration must not become a way around end-to-end encryption or around members' privacy; the server never holds private text anyway.

**Where** `apps/server/src/admin.rs#report_message`; `apps/server/src/admin.rs#rooms`; `apps/server/src/admin.rs#resolve_message`. `apps/desktop/crates/rv-core/src/native/admin.rs` `crates/rv-protocol/src/admin.rs` (the wire types of administration and reports)

**Tests** `apps/server/tests/admin.rs` covers reports reaching administrators and what they may delete. `apps/desktop/crates/rv-core/tests/native_admin.rs`

**Evidence** Moved from brain/decisions.md, section 'Product scope'.

**Revisit** If a legal or moderation duty requires reading unreported content.
