# DEC-20261218-8003d6 Late audio output switches are observed per call

**Kind** Rule

**Status** active

**Who** unknown, implemented in 35c6bbaf8 by the implementing agent.

**When** 2026-10-10

**What** `observeAudioOutput` watches the native `setSinkId` promise of each call-owned AudioContext, because LiveKit's Web Audio output switch does not await it: the promise stays available to callers that await it, a failure from a retired call raises neither a notice nor an unhandled rejection, and a new output request never reaches a closed context.

**Why** An unobserved rejection after hang-up surfaced as an unhandled error and could address a closed context.

**Where** `apps/web/src/voice-output.ts#observeAudioOutput`

**Tests** `apps/web/tests/voice-output.test.ts` `apps/web/tests/voice-lifecycle.mjs`

**Evidence** 35c6bbaf8 (2026-10-10, 'observe late audio output rejections'); brain/architecture/web-client.md, 'Media and security'.

**Revisit** When LiveKit awaits `setSinkId` itself.
