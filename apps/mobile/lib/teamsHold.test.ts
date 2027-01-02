import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { HoldAction, HoldState } from '@rocket-vibe/provider-api/calls';
import { translate, type TranslateFn } from '../ui/messages.ts';
import { callShare } from './callShare.ts';
import { holdActions, holdButton, holdLabel, teamsHold, type CallHold } from './teamsHold.ts';

const t: TranslateFn = (key, params) => translate('en', key, params);
const state = (phase: HoldState['phase'], canHold = false): HoldState => ({
  phase, canHold, since: phase === 'held' ? 1000 : null, shareEnded: false,
});

test('hold needs a connected pair with media support and a current leg', () => {
  const snapshot = () => ({ room: 'a', state: 'connected' });
  assert.equal(teamsHold({ snapshot }, 'a', () => true, () => {}), undefined);
  assert.deepEqual(holdActions(state('live'), true), []);
  assert.deepEqual(holdActions(state('live', true), false), []);
  assert.deepEqual(holdActions(state('live', true), true), ['hold']);
  assert.equal(holdLabel(t, state('live', true), 'Bob', 0), null);
});

test('the timer starts on acceptance and the two failures have different recovery actions', () => {
  assert.deepEqual(holdActions(state('holding'), true), ['resume']);
  assert.deepEqual(holdActions(state('held'), true), ['resume']);
  assert.deepEqual(holdActions(state('resuming'), true), []);
  assert.equal(holdLabel(t, state('held'), 'Bob', 66_543), 'On hold · 1:05');
  assert.equal(holdLabel(t, state('held'), 'Bob', 500), 'On hold · 0:00');
  const refused = state('holdFailed', true);
  assert.deepEqual(holdActions(refused, true), ['hold', 'back']);
  assert.equal(holdLabel(t, refused, 'Bob', 0), 'Couldn’t put Bob on hold. They can’t hear you.');
  assert.equal(holdButton(t, refused, 'hold'), 'Retry');
  assert.equal(holdButton(t, refused, 'back'), 'Back to the call');
  assert.deepEqual(holdActions(state('holdFailed'), true), ['back']);
  assert.deepEqual(holdActions(state('replaced'), true), ['back']);
  const stuck = state('resumeFailed');
  assert.deepEqual(holdActions(stuck, false), ['resume']);
  assert.equal(holdButton(t, stuck, 'resume'), 'Retry');
  assert.equal(holdLabel(t, stuck, 'Bob', 0), 'Couldn’t resume. The call is still on hold.');
});

test('an old button cannot act after a leg change, call switch or screen close', () => {
  let room = 'a', alive = true;
  const actions: HoldAction[] = [];
  const views: (CallHold | null)[] = [];
  const control = teamsHold({
    snapshot: () => ({ room, state: 'connected' }),
    setCallHeld: async () => true,
  }, 'a', () => alive, view => views.push(view))!;
  const stop = control.listen(action => actions.push(action));
  control.show(state('live', true));
  const first = views[0]!;
  first.press('hold');
  control.show(state('holding'));
  first.press('hold');
  views[1]!.press('back');
  views[1]!.press('resume');
  stop();
  control.show(null);
  assert.equal(views[2], null);
  control.listen(action => actions.push(action));
  control.show(state('live', true));
  first.press('hold');
  const second = views[3]!;
  room = 'b';
  second.press('hold');
  control.show(null);
  assert.equal(views.length, 4);
  room = 'a';
  alive = false;
  second.press('hold');
  assert.deepEqual(actions, ['hold', 'resume']);
});

test('only the active call can acknowledge media and post a local share notice', async () => {
  let room = 'a', sharing = true, confirmed = false;
  const requests: [string, boolean][] = [];
  const control = teamsHold({
    snapshot: () => ({ room, sharing, state: 'connected' }),
    async setCallHeld(id, held) {
      requests.push([id, held]);
      return confirmed;
    },
  }, 'a', () => true, () => {})!;
  callShare.begin(true);
  callShare.take(true);
  assert.equal(await control.setHeld(true), false);
  assert.equal(callShare.get().notice, null);
  confirmed = true;
  const pending = control.setHeld(true);
  room = 'b';
  assert.equal(await pending, false);
  assert.equal(await control.setHeld(false), false);
  assert.deepEqual(requests, [['a', true], ['a', true]]);
  assert.equal(callShare.get().notice, null);
  room = 'a';
  assert.equal(await control.setHeld(true), true);
  sharing = false;
  assert.equal(await control.setHeld(false), true);
  assert.deepEqual(callShare.get(), { taken: false, notice: { why: 'localHold' } });
  callShare.begin(false);
});
