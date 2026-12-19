# DEC-20261218-d0d688 Calls in direct rooms ring from the call message

**Kind** Rule

**Status** active

**Who** unknown, recorded in f58443292.

**When** 2026-10-10

**What** The apps ring on a live call message of a two-person room, and on Rocket.Chat trust only the call's record from video-conference.info.

**Why** Rocket.Chat 8.5's own ringing needs the videoconference-enterprise licence and a deprecated DDP method, its push ringing is off on the target server, kChat rings only through its own apps, and any member can post a videoconf message.

**Where** `apps/mobile/lib/callRing.ts#CallRinger`; `apps/mobile/lib/callRing.ts#callSignalOfMessage`; `apps/desktop/crates/rv-core/src/call_ring.rs#signal_of`; `apps/mobile/ui/callRing.tsx#CallRingHost`.

**Tests** `apps/mobile/lib/callRing.test.ts`.

**Evidence** Moved from brain/decisions.md, section 'Other servers'. Probed on 8.5.1 on 2026-10-10 (brain/architecture/rocket-chat-facts.md).

**Revisit** If the target server gets the videoconference licence or Rocket.Chat moves ringing to REST.
