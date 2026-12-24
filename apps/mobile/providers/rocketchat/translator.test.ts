import assert from 'node:assert/strict';
import { test } from 'node:test';

import { memoryStore } from '@rocket-vibe/provider-api/testing';
import { toMessage } from '../../lib/normalize.ts';
import { STREAM_NOTIFY_ROOM, SyncEngine } from '../../lib/sync.ts';
import { bulkDeletedRoom, RcTranslator } from './translator.ts';

const bulk = (criteria: Record<string, unknown>) => ({
  collection: STREAM_NOTIFY_ROOM,
  eventKey: 'r1/deleteMessageBulk',
  args: [{ rid: 'r1', excludePinned: false, ignoreDiscussion: true, ts: {}, users: [], ...criteria }],
});

test('a bulk deletion takes away the messages it names', async () => {
  const { store, messages } = memoryStore();
  for (const id of ['m1', 'm2', 'm3']) await store.upsertMessage(toMessage({ _id: id, rid: 'r1', msg: id, ts: 1, _updatedAt: 1, u: { _id: 'u1', username: 'bob' } })!);
  const event = bulk({ ids: ['m1', 'm3', 'never-cached'] });
  await new SyncEngine(store, new RcTranslator('me', 'u0')).apply(event);
  assert.deepEqual([...messages.keys()], ['m2']);
  assert.equal(bulkDeletedRoom(event), null);
});

test('a bulk deletion that names no message asks for the room to be caught up', () => {
  assert.equal(bulkDeletedRoom(bulk({})), 'r1');
  assert.equal(bulkDeletedRoom({ ...bulk({}), eventKey: 'r1/deleteMessage' }), null);
  assert.deepEqual(new RcTranslator('me', 'u0').translateEvent(bulk({})), { kind: 'silence' });
});
