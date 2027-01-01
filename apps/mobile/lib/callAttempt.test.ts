import assert from 'node:assert/strict';
import { describe, test } from 'node:test';

import { leftHere } from '@rocket-vibe/provider-api/calls';

import { CallAttempt } from './callAttempt.ts';

/** A voice engine whose session opens only when told. */
function engine() {
  const done: string[] = [];
  let room: string | null = null;
  let opened: () => void = () => {};
  return {
    done,
    connect: (id: string) => () => new Promise<boolean>((resolve) => {
      done.push(`connect ${id}`);
      opened = () => { room = id; resolve(true); };
    }),
    opens: () => opened(),
    voice: { snapshot: () => ({ room }), disconnect: async () => { done.push(`disconnect ${room}`); room = null; } },
  };
}

describe('a call screen that closes', () => {
  test('before the voice session opens, none is', async () => {
    const { voice, connect, done } = engine();
    const call = new CallAttempt(voice, 'a');
    call.leave();
    await assert.rejects(call.open(connect('a')), leftHere);
    assert.deepEqual(done, []);
    assert.equal(call.alive, false);
  });

  test('while it opens, it is closed as soon as it is there', async () => {
    const { voice, connect, opens, done } = engine();
    const call = new CallAttempt(voice, 'a');
    const opening = call.open(connect('a'));
    call.leave();
    opens();
    await assert.rejects(opening, leftHere);
    assert.deepEqual(done, ['connect a', 'disconnect a']);
  });

  test('while the call is still being placed, the session ends at once and the placing stops', async () => {
    const { voice, connect, opens, done } = engine();
    const call = new CallAttempt(voice, 'a');
    const opening = call.open(connect('a'));
    opens();
    assert.equal(await opening, true);
    const placing = call.during(new Promise((resolve) => setImmediate(resolve)));
    call.leave();
    call.leave();
    assert.deepEqual(done, ['connect a', 'disconnect a']);
    await assert.rejects(placing, leftHere);
  });

  test("another call's session is left alone", async () => {
    const { voice, connect, opens, done } = engine();
    const first = new CallAttempt(voice, 'a');
    const second = new CallAttempt(voice, 'b').open(connect('b'));
    opens();
    await second;
    first.leave();
    assert.deepEqual(done, ['connect b']);
  });
});

test('an attachment that finishes after the original call changed cannot take the engine', async () => {
  const { voice, connect, opens, done } = engine();
  const opened = new CallAttempt(voice, 'third').open(connect('third'));
  opens();
  await opened;
  const second = new CallAttempt(voice, 'second');
  assert.equal(await second.open(connect('second'), 'first'), false);
  second.leave();
  assert.deepEqual(done, ['connect third']);
});
