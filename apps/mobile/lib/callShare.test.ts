import assert from 'node:assert/strict';
import { test } from 'node:test';

import { CallShare, shareOf } from './callShare.ts';

test('a share is on once captured and taken, whichever comes first', () => {
  const share = new CallShare();
  share.begin(true);
  assert.equal(shareOf(null, share.get().taken), 'off');
  share.press();
  assert.equal(shareOf({ sharing: true, pictured: false }, share.get().taken), 'starting');
  assert.equal(shareOf({ sharing: true, pictured: true }, share.get().taken), 'starting');
  share.take(true);
  assert.equal(shareOf({ sharing: true, pictured: false }, share.get().taken), 'starting');
  assert.equal(shareOf({ sharing: true, pictured: true }, share.get().taken), 'on');
  assert.equal(shareOf({ sharing: false }, share.get().taken), 'off');
});

test('a call whose provider takes no part has only its picture to wait for', () => {
  const share = new CallShare();
  share.begin(false);
  share.press();
  assert.equal(shareOf({ sharing: true, pictured: true }, share.get().taken), 'on');
  assert.equal(shareOf({ sharing: true }, share.get().taken), 'on', 'iOS tells no picture');
});

test('what ended a share stays said until dropped or a new share, which has to be taken again', () => {
  const share = new CallShare();
  let told = 0;
  const unsubscribe = share.subscribe(() => { told += 1; });
  share.begin(true);
  share.take(true);
  share.end({ why: 'taken', name: 'Bob' });
  assert.deepEqual(share.get(), { taken: false, notice: { why: 'taken', name: 'Bob' } });
  share.press();
  assert.deepEqual(share.get(), { taken: false, notice: null });
  const before = told;
  share.press();
  assert.equal(told, before, 'nothing changed');
  unsubscribe();
  share.end({ why: 'held' });
  assert.equal(told, before);
  share.begin(false);
  assert.deepEqual(share.get(), { taken: true, notice: null });
});
