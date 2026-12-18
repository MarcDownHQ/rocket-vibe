# DEC-20261218-c101cd A forwarded message arrives as a quote of its permalink

**Kind** Rule

**Status** active

**Who** unknown, implemented in 9715dd8a2 (desktop) and 247cdcd09 (mobile).

**When** 2026-10-10

**What** Forwarding a message opens a list of the rooms it may go to, searched by name and leaving out encrypted and read-only rooms, and sends the message's permalink alone as a quote in the room picked, as an ordinary send through the outbox (`Session::forward` on the desktop), then opens that room; the server builds the quote.

**Why** The server builds the quote attachment for the target room's members whether or not they can see the source room (probed on 8.5.1), so a permalink quote carries the content, author and context without a copy the server does not know, and never leaks an encrypted message into a plain room.

**Where** `apps/desktop/crates/rv-gtk/src/forward.rs` `apps/desktop/crates/rv-core/src/rooms.rs#forward_targets` `apps/desktop/crates/rv-core/src/actions.rs#forwardable` `apps/mobile/app/forward.tsx`

**Tests** `apps/desktop/crates/rv-core/src/actions.rs` `apps/desktop/crates/rv-core/src/rooms.rs` `apps/mobile/lib/quote.test.ts`

**Evidence** Commits 9715dd8a2 and 247cdcd09 (2026-10-10). brain/features/message-actions.md, entry "Forward". rv-core inline tests cover which messages may be forwarded (`forwardable`) and which rooms may take the quote (`forward_targets`); the GTK dialog has no test of its own.

**Revisit** If a provider adds a native forward route, or quotes stop rendering for members outside the source room.
