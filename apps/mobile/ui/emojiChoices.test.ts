import assert from 'node:assert/strict';
import test from 'node:test';
import { findEmoji, readRecents, toned, withRecent } from './emojiChoices.ts';

test('picker accepts shortcodes, custom names, French keywords and accented searches', () => {
  assert.equal(findEmoji(' :JOY: ', [])[0]?.code, 'joy');
  assert.ok(findEmoji('rire', []).some(({ code }) => code === 'joy'));
  assert.deepEqual(findEmoji('cœur', []), findEmoji('coeur', []));
  assert.ok(findEmoji('coeur', []).some(({ code }) => code === 'heart'));
  assert.deepEqual(findEmoji('SmileBird', ['SmileBird'])[0], { type: 'custom', code: 'SmileBird' });
  assert.deepEqual(findEmoji(':', []), []);
});

test('default tone respects reaction restrictions and avoids duplicate search results', () => {
  assert.equal(toned('wave', 3), 'wave_tone3');
  assert.equal(toned('joy', 3), 'joy');
  assert.equal(
    toned('wave', 3, (code) => code === 'wave'),
    'wave',
  );
  assert.equal(findEmoji('wave', [], 3).filter(({ code }) => code === 'wave_tone3').length, 1);
});

test('history keeps recent choices per account, moves repeat picks to the front and bounds storage', () => {
  const item = { type: 'custom', code: 'SmileBird' } as const;
  const previous = Array.from({ length: 20 }, (_, i) => ({ type: 'standard' as const, code: String(i) }));
  const items = withRecent(previous, item);
  assert.equal(items.length, 14);
  assert.deepEqual(withRecent([...previous, item], item), items);
  const recents = readRecents(JSON.stringify({ one: [item, null, {}], two: previous, bad: false }));
  assert.deepEqual(recents.get('one'), [item]);
  assert.equal(recents.get('two')?.length, 14);
  assert.equal(recents.has('bad'), false);
  assert.equal(readRecents('invalid').size, 0);
});
