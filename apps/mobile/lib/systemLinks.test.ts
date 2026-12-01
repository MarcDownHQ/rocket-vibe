import assert from 'node:assert/strict';
import { test } from 'node:test';

import { consumeRingNonce, isRingNonce } from './ringNonce.ts';
import { allowedSystemPath, systemPathAt } from './systemLinks.ts';

const NONCE = '0123456789abcdef0123456789abcdef';
const kchat = (path: string) => path.startsWith('com.infomaniak.chat:');
const open = (path: string | null) => allowedSystemPath(path, 'rocketvibeShareKey', kchat);

test('room links from outside are routed, an old salon/ one rewritten', () => {
  assert.equal(open('rocketvibe://room/GENERAL?host=chat.example.com'), '/room/GENERAL?roomLink=' + encodeURIComponent('rocketvibe://room/GENERAL?host=chat.example.com'));
  assert.equal(open('rocketvibe://salon/GENERAL'), '/room/GENERAL?roomLink=' + encodeURIComponent('rocketvibe://room/GENERAL'));
  assert.equal(open('rocketvibe://room/bad id'), '/room/invalid?roomLink=invalid');
});

test('the share extension and the kChat sign-in redirect stay where they are', () => {
  assert.equal(open('rocketvibe://dataUrl=rocketvibeShareKey#text'), null);
  assert.equal(open('com.infomaniak.chat://oauth2redirect?code=x'), null);
  assert.equal(open(null), null);
});

test('a ring answer link opens only with one well-formed nonce', () => {
  const call = 'rocketvibe://call-ring/abc123?rid=r1&host=https%3A%2F%2Fchat.example.com&nonce=' + NONCE;
  const voice = 'rocketvibe://voice-ring/ring_1?rid=r1&host=https%3A%2F%2Fv.example.com&nativeScope=%7B%7D&nonce=' + NONCE;
  assert.equal(open(call), call);
  assert.equal(open(voice), voice);
  assert.equal(open('rocketvibe://call-ring/abc123?rid=r1&host=https%3A%2F%2Fchat.example.com'), null);
  assert.equal(open('rocketvibe://call-ring/abc123?rid=r1&nonce=xyz'), null);
  assert.equal(open(call + '&nonce=' + NONCE), null);
  assert.equal(open('rocketvibe://call-ring/abc123'), null);
});

test('every other route is refused from outside', () => {
  for (const path of [
    'rocketvibe://call/abc?rid=r1&account=x',
    'rocketvibe://settings',
    'rocketvibe://unlock-e2e',
    'rocketvibe://admin/users',
    'rocketvibe:///call/abc',
    '/call/abc',
    'rocketvibe://voice/r1',
    'https://example.com/room/GENERAL',
  ]) assert.equal(open(path), null, path);
});

test('a refused link starting the app opens the home screen, the launcher root included', () => {
  const at = (path: string | null, initial: boolean) => systemPathAt(path, initial, 'rocketvibeShareKey', kchat);
  for (const path of ['rocketvibe:///', 'rocketvibe://', 'rocketvibe://settings', 'rocketvibe://call-ring/abc123?rid=r1', null]) {
    assert.equal(at(path, true), '/', String(path));
    assert.equal(at(path, false), null, String(path));
  }
  assert.equal(at('rocketvibe://room/GENERAL', true), '/room/GENERAL?roomLink=' + encodeURIComponent('rocketvibe://room/GENERAL'));
  assert.equal(at('rocketvibe://call-ring/abc123?rid=r1&nonce=' + NONCE, true), 'rocketvibe://call-ring/abc123?rid=r1&nonce=' + NONCE);
  assert.equal(systemPathAt('rocketvibe://settings', true, null, () => { throw new Error('broken'); }), '/');
});

test('a nonce is consumed natively once, its answer reused for the same link', async () => {
  assert.equal(isRingNonce(NONCE), true);
  assert.equal(isRingNonce(NONCE.toUpperCase()), false);
  const asked: string[] = [];
  const consume = async (nonce: string) => { asked.push(nonce); return asked.length === 1; };
  assert.equal(await consumeRingNonce(NONCE, consume), true);
  assert.equal(await consumeRingNonce(NONCE, consume), true);
  assert.deepEqual(asked, [NONCE]);
  assert.equal(await consumeRingNonce('f'.repeat(32), async () => { throw new Error('no module'); }), false);
  assert.equal(await consumeRingNonce('e'.repeat(32), undefined), false);
  assert.equal(await consumeRingNonce(undefined, consume), false);
  assert.equal(await consumeRingNonce('nope', consume), false);
  assert.deepEqual(asked, [NONCE]);
});

test('a consumed nonce fired again after the route settled is refused', async () => {
  let clock = 1_000;
  const now = () => clock;
  const nonce = 'a'.repeat(32);
  const asked: string[] = [];
  const consume = async (value: string) => { asked.push(value); return asked.length === 1; };
  assert.equal(await consumeRingNonce(nonce, consume, now), true);
  clock += 1_000;
  assert.equal(await consumeRingNonce(nonce, consume, now), true);
  clock += 10_000;
  assert.equal(await consumeRingNonce(nonce, consume, now), false);
  assert.deepEqual(asked, [nonce]);
});
