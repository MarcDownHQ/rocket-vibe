import assert from 'node:assert/strict';
import { describe, test } from 'node:test';

import { imageOffset } from './imageZoom.ts';

describe('zoomed image viewer', () => {
  test('a wide photo stays centered vertically, even on a long diagonal drag', () => {
    assert.deepEqual(imageOffset(400, 800, 2, 2.5, 1200, -900), { x: 300, y: 0 });
    assert.deepEqual(imageOffset(400, 800, 2, 2.5, -1200, 900), { x: -300, y: 0 });
  });

  test('a tall screenshot can reach both ends without sliding sideways', () => {
    assert.deepEqual(imageOffset(800, 400, 0.5, 3, 900, -800), { x: 0, y: -400 });
    assert.deepEqual(imageOffset(800, 400, 0.5, 3, -900, 800), { x: 0, y: 400 });
  });

  test('a pinch keeps its offset until an edge is reached, and centers at fit', () => {
    assert.deepEqual(imageOffset(400, 800, 1, 3, 120, -150), { x: 120, y: -150 });
    assert.deepEqual(imageOffset(400, 800, 1, 1, 120, -150), { x: 0, y: 0 });
  });

  test('before dimensions arrive, even an extreme drag stops at the frame edge', () => {
    assert.deepEqual(imageOffset(400, 800, 0, 2, -1200, 900), { x: -200, y: 400 });
  });
});
