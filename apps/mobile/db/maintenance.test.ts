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

test('a failure at any stage of a room purge rolls back every table and permits retry', async t => {
  const { db, adapter, failWhen } = nativeTestDatabase();
  t.after(() => db.close());
  const store = createStore(adapter as SQLiteDatabase, createWriteQueue());
  const tables = [
    ['rooms', 'rid, type'],
    ['subscriptions', 'rid'],
    ['messages', 'rid, id, ts, author_id'],
    ['outbox', 'rid, id, text, created_at'],
    ['uploads', 'rid, id, uri, name, type, created_at'],
    ['drafts', 'key, text, updated_at'],
    ['cursors', 'scope, stream, updated_since'],
  ];
  for (const [table, columns] of tables) {
    const values = columns.split(', ').map(column => {
      if (column === 'type') return "'c'";
      if (['ts', 'updated_at', 'created_at', 'updated_since'].includes(column)) return '1';
      return '$rid';
    });
    const insert = db.prepare(`INSERT INTO ${table} (${columns}) VALUES (${values})`);
    for (const rid of ['gone', 'late', 'live']) insert.run({ $rid: rid });
  }
  const checkRooms = (expected: string[]) => {
    for (const [table, columns] of tables) {
      const key = columns.split(', ')[0];
      const rows = db.prepare(`SELECT ${key} AS rid FROM ${table} ORDER BY 1`).all();
      assert.deepEqual(rows.map(row => row.rid), expected, table);
    }
  };
  const purge = () => store.purgeMissingRooms(['live'], ['gone', 'live']);
  for (let failure = 1; failure <= tables.length; failure++) {
    let calls = 0;
    failWhen(() => ++calls === failure);
    await assert.rejects(purge(), /Injected SQLite write failure/);
    checkRooms(['gone', 'late', 'live']);
  }
  failWhen(null);
  await purge();
  checkRooms(['late', 'live']);
});
