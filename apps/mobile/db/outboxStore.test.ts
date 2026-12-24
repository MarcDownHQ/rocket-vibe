import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { SQLiteDatabase } from 'expo-sqlite';
import { createOutboxStore, createStore } from './store.ts';
import { createWriteQueue } from './writeQueue.ts';
import { toMessage } from '../lib/normalize.ts';
import { nativeTestDatabase } from '../providers/vibez/testDatabase.ts';

test('optimistic text and its send intent roll back together when the second write fails', async () => {
  const h = nativeTestDatabase();
  try {
    const adapter = { ...h.adapter, async getAllAsync<T>(sql: string, params: (string | number | null)[] = []): Promise<T[]> {
      return h.db.prepare(sql).all(...params) as T[];
    } };
    const store = createOutboxStore(adapter as SQLiteDatabase, createWriteQueue());
    const message = { ...toMessage({ _id: 'local1', rid: 'room', msg: 'Hello', u: { _id: 'me', username: 'me' }, ts: 100, _updatedAt: 0 })!, text: 'Hello' };
    h.failWhen(sql => sql.includes('INSERT INTO outbox'));
    await assert.rejects(store.enqueueMessage(message), /Injected SQLite/);
    assert.equal(h.db.prepare('SELECT count(*) AS n FROM messages').get()!.n, 0);
    assert.deepEqual(await store.listToSend(), []);
    h.failWhen(null);
    await store.enqueueMessage(message);
    assert.equal(h.db.prepare('SELECT count(*) AS n FROM messages').get()!.n, 1);
    assert.equal((await store.listToSend())[0].id, message.id);
    assert.equal((await store.listToSend())[0].createdAt, message.ts);
  } finally { h.db.close(); }
});

/** The test adapter wants its parameters spelled out; expo-sqlite does not. */
function lenient(h: ReturnType<typeof nativeTestDatabase>): SQLiteDatabase {
  const { runAsync, getAllAsync } = h.adapter as unknown as Pick<SQLiteDatabase, 'runAsync' | 'getAllAsync'>;
  return {
    ...h.adapter,
    runAsync: (sql: string, params: (string | number | null)[] = []) => runAsync(sql, params),
    getAllAsync: (sql: string, params: (string | number | null)[] = []) => getAllAsync(sql, params),
  } as unknown as SQLiteDatabase;
}

test('a send Teams holds several times shows its first copy, and ends the send still queued', async () => {
  const h = nativeTestDatabase();
  try {
    const raw = lenient(h);
    const queue = createWriteQueue();
    const store = createStore(raw, queue);
    const outbox = createOutboxStore(raw, queue);
    const mine = (id: string, updatedAt: number) => ({
      ...toMessage({ _id: id, rid: 'room', msg: 'Hello', u: { _id: 'me', username: 'me' }, ts: updatedAt, _updatedAt: updatedAt })!, text: 'Hello', sentAs: '77',
    });
    const shown = () => h.db.prepare('SELECT id FROM messages ORDER BY id').all().map((r) => r.id);
    await outbox.enqueueMessage(mine('local1', 0));
    await outbox.markFailed('local1', 'uncertain');
    await store.upsertMessage(mine('room/2000', 2000));
    assert.deepEqual(shown(), ['room/2000']);
    assert.equal(h.db.prepare('SELECT count(*) AS n FROM outbox').get()!.n, 0);
    await store.upsertMessage(mine('room/1000', 1000));
    await store.upsertMessage(mine('room/2000', 3000));
    assert.deepEqual(shown(), ['room/1000']);
    assert.deepEqual(await store.copies!('room/1000'), ['room/1000', 'room/2000']);
    assert.deepEqual(await store.copies!('room/9'), ['room/9']);
    await store.deleteMessage('room/2000');
    assert.deepEqual(shown(), []);
  } finally { h.db.close(); }
});

test('the row Teams accepted gives way to its own copy', async () => {
  const h = nativeTestDatabase();
  try {
    const raw = lenient(h);
    const queue = createWriteQueue();
    const store = createStore(raw, queue);
    const outbox = createOutboxStore(raw, queue);
    const mine = (id: string, text: string, updatedAt: number) => ({
      ...toMessage({ _id: id, rid: 'room', msg: text, u: { _id: 'me', username: 'me' }, ts: 1000, _updatedAt: updatedAt })!, text, sentAs: '77',
    });
    await outbox.enqueueMessage(mine('local1', 'typed', 0));
    await outbox.deleteOutbox('local1');
    await outbox.deleteOptimisticMessage('local1');
    await outbox.upsertMessage(mine('room/1000', 'typed', 1));
    await store.upsertMessage(mine('room/1000', 'from Teams', 1000));
    assert.deepEqual(h.db.prepare('SELECT id, text FROM messages').all().map((r) => [r.id, r.text]), [['room/1000', 'from Teams']]);
  } finally { h.db.close(); }
});

test('the newest message held and which of a page are held leave the sends still queued out', async () => {
  const h = nativeTestDatabase();
  try {
    const store = createStore(lenient(h), createWriteQueue());
    const row = (id: string, ts: number, updatedAt: number) => toMessage({ _id: id, rid: 'room', msg: 'Hello', u: { _id: 'me', username: 'me' }, ts, _updatedAt: updatedAt })!;
    assert.equal(await store.newestMessageAt!('room'), null);
    await store.upsertMessage(row('room/1000', 1000, 9000));
    await store.upsertMessage(row('room/2000', 2000, 2000));
    await store.upsertMessage(row('local', 5000, 0));
    assert.equal(await store.newestMessageAt!('room'), 2000);
    assert.deepEqual(await store.heldMessages!(['room/1000', "room/'3"]), ['room/1000']);
  } finally { h.db.close(); }
});
