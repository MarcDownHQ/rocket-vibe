import assert from 'node:assert/strict';
import { describe, test } from 'node:test';

import { imageOffset, zoomScreen } from './imageZoom.ts';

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

describe('zooming a shared screen', () => {
  const fit = { scale: 1, x: 0, y: 0 };

  test('a moving pinch keeps the detail under the fingers and a tap can restore fit', () => {
    const zoom = zoomScreen(800, 600, 4 / 3, fit, 3, 100, -60, 12, 8);
    assert.deepEqual(zoom, { scale: 3, x: -188, y: 128 });
    assert.deepEqual(zoomScreen(800, 600, 4 / 3, zoom, 0.1), fit);
  });

  test('drags stop at the live frame edges even if the presenter changes shape', () => {
    const far = zoomScreen(400, 800, 2, fit, 3, 0, 0, -900, 1200);
    assert.deepEqual(far, { scale: 3, x: -400, y: 0 });
    const resized = zoomScreen(400, 800, 0.25, far, 1, 0, 0, 0, 1600);
    assert.deepEqual(resized, { scale: 3, x: -100, y: 800 });
    assert.equal(zoomScreen(400, 800, 0, far, 20).scale, 12);
  });
});
