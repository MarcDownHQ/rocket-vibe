import assert from 'node:assert/strict';
import { test } from 'node:test';

import { onStage } from './callStage.ts';

const me = { name: 'me', local: true, screen: true };
const bob = { name: 'Bob', local: false, screen: true };
const cat = { name: 'Cat', local: false, screen: false };

test('their shared screen is on the stage, mine only when nobody else shares', () => {
  assert.equal(onStage([me, bob, cat]), bob);
  assert.equal(onStage([me, cat]), me);
  assert.equal(onStage([me, { ...bob, screen: false }, cat]), me);
  assert.equal(onStage([{ ...me, screen: false }, cat]), undefined);
});
