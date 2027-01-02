import assert from 'node:assert/strict';
import { test } from 'node:test';

import { canStartShare, livePreview, onStage, screenPresenter } from './callStage.ts';

const me = { name: 'me', local: true, screen: true };
const bob = { name: 'Bob', local: false, screen: true };
const cat = { name: 'Cat', local: false, screen: false };

test('their shared screen is on the stage, mine only when nobody else shares', () => {
  assert.equal(onStage([me, bob, cat]), bob);
  assert.equal(onStage([me, cat]), me);
  assert.equal(onStage([me, { ...bob, screen: false }, cat]), me);
  assert.equal(onStage([{ ...me, screen: false }, cat]), undefined);
});

test('only the live outgoing picture gets an outline, even beside a remote stage', () => {
  const member = { speaking: false, muted: false, deafened: false, level: 0 };
  const local = { ...member, ...me, identity: 'me' };
  const remote = { ...member, ...bob, identity: 'bob' };
  const call = { state: 'connected' as const, participants: [remote, local], sharing: true, pictured: true };
  assert.equal(onStage(call.participants), remote);
  assert.equal(livePreview(call, true), 'me');
  assert.equal(livePreview(call, false), undefined);
  assert.equal(livePreview({ ...call, pictured: false }, true), undefined);
  assert.equal(livePreview({ ...call, participants: [remote] }, true), undefined);
  assert.equal(livePreview({ ...call, sharing: false }, true), undefined);
  assert.equal(livePreview({ ...call, state: 'reconnecting' }, true), undefined);
  assert.equal(livePreview({ ...call, state: 'disconnected' }, true), undefined);
});

test('consent to replace a Teams presenter applies only to that presenter in the same live call', () => {
  const member = { speaking: false, muted: false, deafened: false, level: 0 };
  const remote = { ...member, ...bob, identity: 'bob' };
  const call = { state: 'connected' as const, room: 'one', participants: [remote] };
  const presenter = screenPresenter(call);
  assert.equal(presenter, 'bob');
  assert.equal(canStartShare(call, 'one', presenter), true);
  assert.equal(canStartShare(call, 'one', undefined), false);
  assert.equal(canStartShare(call, 'one', 'cat'), false);
  assert.equal(canStartShare(call, 'two', presenter), false);
  assert.equal(canStartShare({ ...call, state: 'disconnected' }, 'one', presenter), false);
  assert.equal(canStartShare({ ...call, sharing: true }, 'one', presenter), false);

  const alone = { ...call, participants: [{ ...member, ...me, identity: 'me' }] };
  assert.equal(screenPresenter(alone), undefined);
  assert.equal(canStartShare(alone, 'one', presenter), false);
  assert.equal(canStartShare(alone, 'one', undefined), true);
});
