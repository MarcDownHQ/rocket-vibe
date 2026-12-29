import assert from 'node:assert/strict';
import test from 'node:test';
import { ARROW_WIDTH, formatScroll } from './formatScroll.ts';

test('formatting arrows only appear when the full bar cannot fit its buttons', () => {
  assert.equal(formatScroll(0, 420, 0), null);
  assert.equal(formatScroll(420, 420, 0), null);
  assert.equal(formatScroll(500, 420, 120), null);
  assert.equal(formatScroll(110, 420, 0), null);
});

test('paging reveals the final button, overlaps the previous page and respects swipe offsets', () => {
  const width = 300;
  const content = 580;
  const viewport = width - 2 * ARROW_WIDTH;
  const end = content - viewport;
  const start = formatScroll(width, content, 0);
  assert.ok(start && start.previous === null && start.next !== null);
  assert.ok(start.next > 0 && start.next < viewport);
  assert.equal(formatScroll(width, content, start.next)?.previous, 0);
  assert.equal(formatScroll(width, content, 215)?.next, end);
  assert.equal(formatScroll(width, content, end)?.next, null);
  assert.equal(formatScroll(width, content, end + 100)?.previous, end - start.next);
});
