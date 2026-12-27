import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { SQLiteDatabase } from 'expo-sqlite';
import { nativeTestDatabase } from '../providers/vibez/testDatabase.ts';
import { createStore } from './store.ts';
import { createWriteQueue } from './writeQueue.ts';

test('a covered snapshot waits for earlier writes without opening a transaction', async (t) => {
  const { db, adapter } = nativeTestDatabase();
  t.after(() => db.close());
  const queue = createWriteQueue();
  const events: string[] = [];
  const store = createStore({
    ...adapter,
    async withTransactionAsync(job: () => Promise<void>) {
      events.push('transaction');
      await adapter.withTransactionAsync(job);
    },
  } as SQLiteDatabase, queue);
  const write = queue(async () => {
    await Promise.resolve();
    events.push('write');
  });
  const purge = store.purgeMissingRooms(['b', 'extra', 'a', 'b'], ['a', 'b'])
    .then(() => events.push('purge'));
  await Promise.all([write, purge]);
  assert.deepEqual(events, ['write', 'purge']);
});

test('equal list sizes can hide a missing room, and a later arrival survives the purge', async (t) => {
  const { db, adapter } = nativeTestDatabase();
  t.after(() => db.close());
  const store = createStore({
    ...adapter,
    getAllAsync: (sql: string) => adapter.getAllAsync(sql, []),
  } as SQLiteDatabase, createWriteQueue());
  await store.writeCursor('alive', 'messages', 1);
  await store.writeCursor('gone', 'messages', 1);
  const known = await store.listKnownRids();
  await store.writeCursor('late', 'messages', 1);
  await store.purgeMissingRooms(['alive', 'alive'], known);
  assert.deepEqual((await store.listKnownRids()).sort(), ['alive', 'late']);
});
