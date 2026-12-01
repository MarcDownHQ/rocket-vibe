import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Cooldown, monotonicNow, responseNow, savedWait, setMonotonicClock } from './monotonic.ts';

test('a cooldown counts down on the monotonic clock whatever the wall clock does', t => {
  let mono = 1_000;
  setMonotonicClock(() => mono);
  t.after(() => setMonotonicClock(null));
  t.mock.timers.enable({ apis: ['Date'], now: 1_800_000_000_000 });
  const cooldown = new Cooldown();
  cooldown.start(60_000);
  t.mock.timers.setTime(1_800_000_000_000 - 3_600_000);
  mono += 10_000;
  assert.equal(cooldown.remaining(), 50_000);
  t.mock.timers.setTime(1_800_000_000_000 + 86_400_000);
  assert.equal(cooldown.remaining(), 50_000);
  mono += 50_000;
  assert.equal(cooldown.remaining(), 0);
  cooldown.start(0);
  assert.equal(cooldown.remaining(), 0);
  cooldown.start(Number.NaN);
  assert.equal(cooldown.remaining(), 0);
  cooldown.start(5);
  cooldown.clear();
  assert.equal(cooldown.remaining(), 0);
});

test('the default monotonic clock is performance.now', () => {
  setMonotonicClock(null);
  const before = performance.now();
  const read = monotonicNow();
  assert.ok(read >= before && read <= performance.now());
});

test('a saved deadline is clamped to the longest wait and never negative', () => {
  assert.equal(savedWait(10_000, 4_000, 300_000), 6_000);
  assert.equal(savedWait(10_000 + 3_600_000, 10_000, 300_000), 300_000);
  assert.equal(savedWait(10_000, 20_000, 300_000), 0);
  assert.equal(savedWait(Number.NaN, 0, 300_000), 0);
});

test('the response Date header is the clock an epoch reset is measured against', () => {
  assert.equal(responseNow('Tue, 01 Dec 2026 10:00:00 GMT', 5), Date.UTC(2026, 11, 1, 10));
  assert.equal(responseNow(null, 5), 5);
  assert.equal(responseNow('not a date', 5), 5);
});
