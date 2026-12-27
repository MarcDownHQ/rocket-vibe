import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { createStore, MESSAGES_KEPT_PER_ROOM as quota } from '../db/store.ts';
import { createWriteQueue } from '../db/writeQueue.ts';
import { reconcileRooms } from '../lib/catchUp.ts';
import { nativeTestDatabase } from '../providers/vibez/testDatabase.ts';

console.log(process.version, 'SQLite', process.versions.sqlite, 'median ms over five runs');
for (const [rooms, perRoom, response] of [
  [20, 100, 'live'],
  [1000, quota, 'live'],
  [1000, quota + 1, 'live'],
  [1000, quota, 'slow'],
  [1000, quota, 'missing'],
  [1000, quota, 'empty'],
]) {
  const { db, adapter } = nativeTestDatabase();
  const put = db.prepare(`INSERT INTO messages(id,rid,ts,author_id,text,updated_at)
    VALUES(?,?,?,'uid',?,?)`);
  const subscriptions = Array.from({ length: rooms }, (_, i) => ({ rid: 'room' + i }));
  const body = 'x'.repeat(120);
  db.exec('BEGIN');
  for (const { rid } of subscriptions) {
    for (let i = 0; i < perRoom; i++) put.run(rid + '_' + i, rid, i, body, i + 1);
  }
  db.exec('COMMIT');

  const queue = createWriteQueue();
  let times;
  const store = createStore({
    ...adapter,
    async getAllAsync(sql, params = []) {
      const start = performance.now();
      const rows = db.prepare(sql).all(...params);
      times.snapshot = performance.now() - start;
      return rows;
    },
    async withTransactionAsync(job) {
      db.exec('SAVEPOINT purge');
      await job();
      db.exec('RELEASE purge');
    },
  }, queue);
  const samples = [];
  for (let run = 0; run < 5; run++) {
    db.exec('SAVEPOINT sample');
    times = { snapshot: 0, purge: 0, retention: 0 };
    const timed = (key, fn) => async (...args) => {
      const start = performance.now();
      const result = await fn(...args);
      times[key] = performance.now() - start;
      return result;
    };
    const syncStore = {
      ...store,
      purgeMissingRooms: timed('purge', store.purgeMissingRooms),
    };
    const client = {
      async get() {
        if (response === 'slow') await delay(250);
        if (response === 'empty') return {};
        if (response === 'missing') {
          await queue(async () => put.run('new', 'new', 1, body, 1));
          return { update: subscriptions.slice(1) };
        }
        return { update: subscriptions };
      },
    };
    const start = performance.now();
    await Promise.all([
      reconcileRooms(client, { syncStore }),
      timed('retention', store.applyRetention)(quota),
    ]);
    times.total = performance.now() - start;
    samples.push(times);
    const expected = response === 'missing' ? (rooms - 1) * quota + 1 : rooms * Math.min(perRoom, quota);
    assert.equal(db.prepare('SELECT count(*) AS n FROM messages').get().n, expected);
    if (response === 'missing') assert.ok(db.prepare("SELECT 1 FROM messages WHERE rid = 'new'").get());
    db.exec('ROLLBACK TO sample; RELEASE sample');
  }
  const medians = Object.fromEntries(Object.keys(samples[0]).map(key => [
    key, samples.map(s => s[key]).sort((a, b) => a - b)[2].toFixed(3),
  ]));
  console.log(rooms, perRoom, response, medians);
  db.close();
}
