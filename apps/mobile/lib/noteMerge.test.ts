import assert from 'node:assert/strict';
import { test } from 'node:test';
import { mergeNotes, notePosition } from './noteMerge.ts';

test('separate edits survive a save in flight and use Unicode positions', () => {
  assert.equal(mergeNotes('a🦄bc', 'a🦄bc!', '🧡🦄bc'), '🧡🦄bc!');
  assert.equal(mergeNotes('abc', 'a🧡bc', 'ab'), 'a🧡b');
  assert.equal(mergeNotes('abc', 'aXc', 'aYc'), null);
  assert.equal(mergeNotes('abc', 'aXc', 'aXc'), 'aXc');
  assert.equal(notePosition('abc\n🦄abc', 6), '2:3');
});
