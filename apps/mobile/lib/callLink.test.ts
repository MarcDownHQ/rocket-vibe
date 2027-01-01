import assert from 'node:assert/strict';
import { test } from 'node:test';

import { CallLink } from './callLink.ts';

/** Plays `steps` at their second and notes when the socket and the timers change. */
function played(steps: [number, (link: CallLink) => void][]): { socket: string[]; timers: string[] } {
  const link = new CallLink();
  const socket: string[] = [], timers: string[] = [];
  let at = 0, open = link.open, awake = link.awake;
  link.onChange(() => {
    if (link.open !== open) socket.push(`${at} ${link.open ? 'open' : 'close'}`);
    if (link.awake !== awake) timers.push(`${at} ${link.awake ? 'on' : 'off'}`);
    open = link.open;
    awake = link.awake;
  });
  for (const [second, step] of steps) {
    at = second;
    step(link);
  }
  return { socket, timers };
}
const front = (link: CallLink) => link.seen('active');
const behind = (link: CallLink) => link.seen('background');

test('a call holds the socket open until it is over, whatever is in front', () => {
  let over = () => {};
  assert.deepEqual(played([
    [0, (link) => { over = link.hold(); }], [1, behind], [60, front], [70, behind], [90, () => over()],
  ]), { socket: ['90 close'], timers: ['0 on', '90 off'] });
});

test('without a call the socket closes as soon as the app is behind', () => {
  assert.deepEqual(played([[1, behind], [60, front]]), { socket: ['1 close', '60 open'], timers: [] });
});

test('the consent to share and the shared app leave the socket open', () => {
  let over = () => {}, answered = false;
  const seen = played([
    [0, (link) => { over = link.hold(); }], [0.2, behind], [4, front], [6, behind],
    [7, (link) => { answered = link.open; }], [320, () => over()],
  ]);
  assert.equal(answered, true);
  assert.deepEqual(seen.socket, ['320 close']);
});

test('a call answered with the app behind opens the socket again', () => {
  let over = () => {};
  assert.deepEqual(played([[1, behind], [5, (link) => { over = link.hold(); }], [9, () => over()]]).socket,
    ['1 close', '5 open', '9 close']);
});

test('a call ends once, and the next one keeps its own hold', () => {
  const link = new CallLink();
  const first = link.hold(), second = link.hold();
  behind(link);
  first();
  first();
  assert.equal(link.open, true);
  second();
  assert.equal(link.open, false);
});

test('an inactive app is neither behind nor in front', () => {
  const link = new CallLink();
  link.seen('inactive');
  assert.equal(link.open, true);
  behind(link);
  link.seen('inactive');
  assert.equal(link.open, false);
});

test('idle waits for the last call', async () => {
  const link = new CallLink();
  await link.idle();
  const first = link.hold(), second = link.hold();
  let idle = false;
  const waiting = link.idle().then(() => { idle = true; });
  first();
  await Promise.resolve();
  assert.equal(idle, false);
  second();
  await waiting;
  assert.equal(idle, true);
});

test('what runs during a call stops with it', (t) => {
  t.mock.timers.enable({ apis: ['setInterval'] });
  const link = new CallLink();
  let ran = 0;
  const stop = link.during(5000, () => { ran += 1; });
  t.mock.timers.tick(20_000);
  assert.equal(ran, 0);
  const over = link.hold();
  t.mock.timers.tick(10_000);
  link.hold()();
  t.mock.timers.tick(5000);
  assert.equal(ran, 3);
  over();
  t.mock.timers.tick(20_000);
  assert.equal(ran, 3);
  link.hold();
  stop();
  t.mock.timers.tick(20_000);
  assert.equal(ran, 3);
});
