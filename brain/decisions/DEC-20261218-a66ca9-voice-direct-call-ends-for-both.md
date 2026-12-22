# DEC-20261218-a66ca9 A direct call ends for both after a 2 s grace

**Kind** Rule

**Status** active

**Who** Not recorded; implemented with the voice controls (7c916f84b era).

**When** 2026-10-07

**What** In a direct room, once the other person has been gone for 2 s, the remaining side hangs up too.

**Why** Two people in a call, alone it is over; the 2 s grace rides out a reconnection or a device switch.

**Where** `apps/desktop/crates/rv-ffi/src/native_voice.rs#DIRECT_GRACE` `apps/desktop/crates/rv-gtk/src/chat_voice.rs#company` `apps/mobile/lib/voice.ts#DIRECT_GRACE_MS` `apps/web/src/voice.ts#peerLeaveTimer`

**Tests** `apps/mobile/lib/voice.test.ts` (a direct call hangs up once the other person left, after a grace); `apps/web/tests/voice-lifecycle.mjs`

**Evidence** Moved from brain/decisions.md, section 'Voice'. Brain 7c916f84b (2026-10-07).

**Revisit** If direct rooms gain more than two members or users want to wait for a reconnection longer.
