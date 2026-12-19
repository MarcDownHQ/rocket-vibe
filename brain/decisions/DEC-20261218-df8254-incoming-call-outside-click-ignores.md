# DEC-20261218-df8254 An incoming call dismissed by a click outside is ignored, not declined

**Kind** Rule

**Status** active

**Who** The review of the click-outside rule decided.

**When** 2026-10-08

**What** A click or tap outside, Escape or Back on an incoming call prompt hides it and stops the local ringtone only; the caller hears it ring until it times out as missed, and Decline stays an explicit button, in every app.

**Why** An outside click takes no action and declining is one: it tells the caller and ends the ring.

**Where** `apps/desktop/crates/rv-gtk/src/chat_call_ring.rs`; `apps/mobile/app/call-ring/[callId].tsx`; `apps/desktop/macos/Sources/RocketVibeKit/AppModel.swift`.

**Tests** `apps/mobile/lib/callRing.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Desktop'. Recorded in f184e62ce. No test drives the outside click itself.

**Revisit** If people ask for an outside click to silence and decline.
