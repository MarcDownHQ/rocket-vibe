import assert from 'node:assert/strict';
import { test } from 'node:test';

import { HoldMusic, holdMusic } from './holdMusic.ts';

const member = (identity: string, local = false) => ({ identity, speaking: false, muted: false, deafened: false, level: 0, local });

test('the hold music plays alone once connected, and stops for company', () => {
  const me = member('me', true);
  assert.equal(holdMusic({ state: 'connecting', participants: [me] }, false, true), false, 'never while connecting');
  assert.equal(holdMusic({ state: 'connected', participants: [me] }, false, true), true);
  assert.equal(holdMusic({ state: 'connected', participants: [me], localHold: true }, false, true), false);
  assert.equal(holdMusic({ state: 'connected', participants: [me] }, true, true), false, 'the ringback has the floor');
  assert.equal(holdMusic({ state: 'connected', participants: [me] }, false, false), false, 'turned off');
  assert.equal(holdMusic({ state: 'connected', participants: [me, member('me')] }, false, true), true, 'this account elsewhere is no company');
  assert.equal(holdMusic({ state: 'connected', participants: [me, member('bob')] }, false, true), false);
  assert.equal(holdMusic({ state: 'reconnecting', participants: [me] }, false, true), false);
  assert.equal(holdMusic({ state: 'disconnected', participants: [] }, false, true), false, 'never after the call');
});

test('the loop starts and stops once per change, and stops only what it started', async () => {
  const played: boolean[] = [];
  const hold = new HoldMusic(async (on) => { played.push(on); });
  hold.set(false);
  hold.set(true);
  hold.set(true);
  hold.set(false);
  hold.set(false);
  assert.deepEqual(played, [true, false]);
});
