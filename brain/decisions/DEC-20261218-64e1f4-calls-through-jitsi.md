# DEC-20261218-64e1f4 Calls go through the server's Jitsi video conference

**Kind** Rule

**Status** active

**Who** unknown, implemented in 61fc7d4c3.

**When** 2026-07-12

**What** Calls use the server's configured video conference (Jitsi) through the REST route `video-conference.join`, not `@rocket.chat/media-signaling`.

**Why** The roadmap avoided Rocket.Chat's media signaling stack; joining the configured conference over REST follows REST to act and needs no call stack of our own.

**Where** `apps/mobile/lib/call.ts`; `apps/mobile/app/call/[callId].tsx`; `apps/desktop/crates/rv-core/src/actions.rs`; `apps/mobile/ui/roomHeader.tsx`.

**Tests** `apps/mobile/lib/call.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Product scope'. First shipped in 61fc7d4c3.

**Revisit** If the target server switches to Rocket.Chat's native voice/video calls.
