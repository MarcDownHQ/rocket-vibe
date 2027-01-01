# DEC-20270101-6bb0bb Teams desktop call retry

**Kind** Rule

**Status** active

**Who** The maintainer requested reliable Teams calls and a call window that stays open after a failure. The implementing agent chose separate voice controllers for each retry.

**When** 2027-01-01

**What** Open the GPUI or GTK window when the user asks for a Teams call. Show Cancel during placement, keep the reason after a failure and let the user call or join again. Resolve an external Teams link only on request. Retry an incoming call through its room, never through an expired invitation.

**Why** A rejected placement used to close the window and lose the reason. A fresh controller isolates a retry from the previous call’s pending requests and media events. A temporary ring key without a chat has no safe callback target.

**Where** `apps/desktop/crates/rv-core/src/i18n.rs`, `apps/desktop/crates/rv-core/src/teams_call.rs`, `apps/desktop/crates/rv-core/src/voice.rs`, `apps/desktop/crates/rv-gpui/src/chat_calls.rs`, `apps/desktop/crates/rv-gpui/src/chat_rooms.rs`, `apps/desktop/crates/rv-gpui/src/chat_rows.rs`, `apps/desktop/crates/rv-gpui/src/native_call.rs`, `apps/desktop/crates/rv-gtk/src/chat.rs`, `apps/desktop/crates/rv-gtk/src/chat_call_ring.rs`, `apps/desktop/crates/rv-gtk/src/native_call.rs`.

**Tests** `apps/desktop/crates/rv-core/tests/teams_call.rs`.

**Evidence** The local calling service rejects a placement and answers a cancelled request late. In the two Linux windows a temporary fixture simulated a 403, then an audio failure on retry, then a pending connection that Cancel closed. DEC-20270101-def6dc covers mobile.

**Revisit** When Teams supplies a callback destination for an invitation without a chat or the browser fallback changes.
