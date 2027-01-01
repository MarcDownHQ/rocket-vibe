# DEC-20270101-3636ad Teams desktop request limits

**Kind** Rule

**Status** active

**Who** The maintainer requested reliable Teams calls. The implementing agent chose a second subscription to the existing push stream.

**When** 2027-01-01

**What** On desktop a Teams call ends within one second of a local hang-up or a matching end event even during a blocked request. Cancel pending work and send a local leave separately. Allow 15 seconds per request and 45 for a lease poll, including one token renewal on a 401. Treat a missing or expired invitation as declined. Show a notice on other decline failures.

**Why** An outstanding media offer could prevent the signalling loop from seeing that the other party had left. A failed decline could leave other devices ringing without telling the user.

**Where** `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/src/session.rs`, `apps/desktop/crates/rv-core/src/teams_call.rs`, `apps/desktop/crates/rv-core/src/teams_call/running.rs`, `apps/desktop/crates/rv-ffi/src/background.rs`, `apps/desktop/crates/rv-ffi/src/lib.rs`, `apps/desktop/crates/rv-gpui/src/chat_calls.rs`, `apps/desktop/crates/rv-gpui/src/window_rings.rs`, `apps/desktop/crates/rv-gtk/src/chat_call_ring.rs`, `apps/desktop/crates/rv-gtk/src/window.rs`, `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`, `crates/rv-teams/src/service.rs`.

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs`. The session tests in `apps/desktop/crates/rv-core/src/session.rs` check the decline notice.

**Evidence** The local calling service delays both a route update and a screen share offer during hang-up. It also delays polling and rejects both kinds of token. See DEC-20270101-e22743 for mobile.

**Revisit** If Teams changes the lease duration, end callbacks or authentication used for declines.
