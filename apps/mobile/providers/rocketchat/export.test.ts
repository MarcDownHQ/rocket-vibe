import assert from 'node:assert/strict';
import { test } from 'node:test';

import { ActionsRC } from './actions.ts';
import { EXPORT_PAGE } from './history.ts';
import type { RestClient } from '../../lib/rest.ts';

const doc = (id: string, ts: number, over: Record<string, unknown> = {}) => ({
  _id: id, rid: 'r1', msg: `m ${id}`, ts: new Date(ts).toISOString(), u: { _id: 'u1', username: 'alice' }, _updatedAt: new Date(ts).toISOString(), ...over,
});

function server(pages: (params: Record<string, unknown>) => Record<string, unknown>[]) {
  const calls: { path: string; params: Record<string, unknown> }[] = [];
  const client = {
    get: async (path: string, options: { params: Record<string, unknown> }) => {
      calls.push({ path, params: options.params });
      return { messages: pages(options.params) };
    },
  } as unknown as RestClient;
  return { actions: new ActionsRC(client), calls };
}

test('the export pages back from the oldest instant, inclusively, thread replies included', async () => {
  const full = Array.from({ length: EXPORT_PAGE }, (_, i) => doc(`m${i}`, 100_000 - i * 10));
  const { actions, calls } = server((params) => (params.latest === undefined ? full : [doc('m99', 100_000 - 990), doc('reply', 5_000, { tmid: 'm1' })]));
  const first = await actions.historyBefore('r1', 'p', null);
  assert.equal(first.messages.length, EXPORT_PAGE);
  assert.equal(first.next, String(100_000 - (EXPORT_PAGE - 1) * 10));
  const second = await actions.historyBefore('r1', 'p', first.next);
  assert.deepEqual(second.messages.map((m) => [m.id, m.threadId]), [['m99', null], ['reply', 'm1']]);
  assert.equal(second.next, null, 'a short page is the room start');
  assert.deepEqual(calls.map((c) => c.path), ['groups.history', 'groups.history']);
  assert.deepEqual(calls[1]?.params, { roomId: 'r1', count: EXPORT_PAGE, latest: new Date(Number(first.next)).toISOString(), inclusive: true, showThreadMessages: true });
});

test('a full page of one millisecond steps back rather than looping', async () => {
  const same = Array.from({ length: EXPORT_PAGE }, (_, i) => doc(`s${i}`, 7_000));
  const { actions } = server(() => same);
  const page = await actions.historyBefore('r1', 'c', '7000');
  assert.equal(page.next, '6999');
});

test('the route follows the room type', async () => {
  const { actions, calls } = server(() => []);
  await actions.historyBefore('r1', 'c', null);
  await actions.historyBefore('r1', 'd', null);
  assert.deepEqual(calls.map((c) => c.path), ['channels.history', 'im.history']);
});
