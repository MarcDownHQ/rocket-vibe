import assert from 'node:assert/strict';
import { test } from 'node:test';

import { teamsCallEnd, teamsRequestFailure, teamsRetryTarget } from './teamsCallEnd.ts';

test('a failed Teams call stays on screen with its reason and a fresh call action', () => {
  for (const reason of ['connection_failed', 'connect_failed', 'no_answer', 'connection_lost']) {
    assert.deepEqual(teamsCallEnd(reason, 'chat', false), {
      reason, retry: { room: 'chat', label: 'call.callAgain' },
    });
  }
  assert.equal(teamsCallEnd('client_initiated', 'chat', false), null);
});

test('a refused placement explains the refusal without exposing the server message', () => {
  const refused = Object.assign(new Error('private response'), { status: 403 });
  assert.deepEqual(teamsCallEnd(teamsRequestFailure(refused), 'chat', false), {
    reason: 'not_allowed', retry: { room: 'chat', label: 'call.callAgain' },
  });
  assert.equal(teamsRequestFailure(new Error('private response')), 'connect_failed');
  assert.equal(teamsRequestFailure({ status: 0 }), 'connection_lost');
  assert.equal(teamsRequestFailure({ status: 504 }), 'timed_out');
  assert.equal(teamsRequestFailure(new Error('call_not_running')), 'not_found');
});

test('meetings offer to join again and invitations without a chat cannot redial', () => {
  assert.deepEqual(teamsCallEnd('connection_failed', 'meeting', true)?.retry,
    { room: 'meeting', label: 'call.joinAgain' });
  assert.deepEqual(teamsCallEnd('no_answer', 'teams-ring:123', false), { reason: 'no_answer', retry: null });
  assert.equal(teamsCallEnd('no_answer', undefined, true)?.retry, null);
});

test('calling back after switching calls uses the new room and drops the previous invitation', () => {
  const first = { rid: 'first', callId: 'original', title: 'First', incoming: 'used', membership: 'old' };
  const again = teamsCallEnd('connection_failed', 'second', false)?.retry;
  assert.ok(again);
  assert.deepEqual({ ...first, ...teamsRetryTarget(again.room, 'Second') }, {
    title: 'Second', rid: 'second', callId: 'second', placing: true, incoming: undefined, membership: undefined,
  });
});
