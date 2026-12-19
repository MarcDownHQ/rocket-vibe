# DEC-20261218-e64a3b The web incoming-call prompt waits for Answer or Decline

**Kind** Rule

**Status** active

**Who** unknown, implemented in 376da30b6 ('require incoming call decisions').

**When** 2026-10-12

**What** In the browser the incoming-call prompt is the one dialog created with `dismissible: false`: a click outside or Escape leaves it open, sends no answer and allocates no media, so the ring stays pending until Answer, Decline or its timeout; every other web dialog closes on its backdrop and Escape.

**Why** A stray click in a busy tab must not silently swallow a call; the native apps instead hide the prompt and keep the caller ringing (DEC-20261218-df8254), so this is a web-only difference.

**Where** `apps/web/src/dom.ts#createDialog` `apps/web/src/voice.ts`

**Tests** `apps/web/tests/incoming-call.mjs` (outside click and Escape keep the real ring pending without an answer or media allocation)

**Evidence** 376da30b6 (2026-10-12); brain/architecture/web-client.md: 'createDialog({dismissible:false}) protects only incoming-call prompts'. Whether the maintainer meant the web to differ from DEC-20261218-df8254 is not recorded.

**Revisit** Align with DEC-20261218-df8254 or record the difference as intended in brain/parity.md.
