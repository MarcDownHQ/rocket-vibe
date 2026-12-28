import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test, type TestContext } from 'node:test';
import { setImmediate as drain } from 'node:timers/promises';
import { createWriteQueue } from '../../db/writeQueue.ts';
import type { Session } from '../../lib/auth.ts';
import { NativeChat } from './chat.ts';
import { NativeStore } from './store.ts';
import { nativeTestDatabase } from './testDatabase.ts';
import { NativeTransport } from './transport.ts';

const fixture = JSON.parse(readFileSync(new URL('../../../../docs/protocol/v1.fixture.json', import.meta.url), 'utf8'));
const session: Session = {
  baseUrl: 'https://mock.invalid', authToken: 'test-token', userId: fixture.session.user.id,
  username: 'alice', kind: 'vibez', siteUrl: null, nativeInstanceId: fixture.discovery.instance_id,
  nativeDataEpoch: fixture.discovery.data_epoch,
};

function runner(t: TestContext, fetcher: typeof fetch) {
  const { db, adapter } = nativeTestDatabase();
  const store = new NativeStore(adapter, createWriteQueue(), session);
  const transport = new NativeTransport(session.baseUrl, fetcher);
  transport.restore(session.authToken);
  const chat = new NativeChat(session, store, () => assert.fail('Unexpected send'), { transport });
  t.after(() => { chat.stop(); db.close(); });
  return chat;
}

function blocked(signal: AbortSignal): Promise<Response> {
  return new Promise((_, reject) => signal.addEventListener('abort', () => reject(signal.reason), { once: true }));
}

test('suspend, immediate resume, refresh and stop release only the obsolete discovery', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const reads: AbortSignal[] = [];
  const writes: AbortSignal[] = [];
  let finishWrite!: (response: Response) => void;
  const chat = runner(t, async (url, init) => {
    const signal = init!.signal!;
    if (init?.method === 'PUT') {
      writes.push(signal);
      return new Promise<Response>(resolve => { finishWrite = resolve; });
    }
    assert.equal(url, session.baseUrl + '/.well-known/vibez');
    reads.push(signal);
    return blocked(signal);
  });
  const write = chat.transport.setPresence('online');
  chat.resume();
  for (let i = 0; i < 4; i++) {
    t.mock.timers.tick(1);
    await drain();
    assert.equal(reads.length, i + 1);
    assert.equal(reads[i].aborted, false);
    if (i < 2) {
      chat.suspend();
      if (i === 0) {
        await drain();
        t.mock.timers.tick(400);
        assert.equal(reads.length, 1);
      }
      chat.resume();
    } else if (i === 2) chat.refresh();
    else chat.stop();
    assert.equal(reads[i].aborted, true);
    await drain();
    assert.deepEqual(chat.status, { online: false, error: null });
  }
  chat.resume();
  t.mock.timers.tick(1000);
  await drain();
  assert.equal(reads.length, 4);
  assert.equal(writes.length, 1);
  assert.equal(writes[0].aborted, false);
  finishWrite(new Response(null, { status: 204 }));
  await write;
});

test('a live discovery keeps its 15 second network timeout', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  let signal!: AbortSignal;
  const chat = runner(t, async (_, init) => {
    signal = init!.signal!;
    return blocked(signal);
  });
  const connecting = chat.connect();
  await drain();
  t.mock.timers.tick(14_999);
  assert.equal(signal.aborted, false);
  t.mock.timers.tick(1);
  await assert.rejects(connecting, /network_or_protocol_error/);
  assert.equal(chat.status.error, 'network_or_protocol_error');
});

test('suspending before the frame queue drains skips discovery', async t => {
  let requests = 0;
  const chat = runner(t, async () => { requests++; return Response.json(fixture.discovery); });
  const connecting = chat.connect();
  chat.suspend();
  await connecting;
  assert.equal(requests, 0);
});

test('a late discovery reply after suspension cannot commit the snapshot', async t => {
  let discoveries = 0;
  let signal!: AbortSignal;
  let reply!: (response: Response) => void;
  const chat = runner(t, async (url, init) => {
    if (String(url).endsWith('/me')) return Response.json(fixture.session.user);
    if (String(url).endsWith('/sync/snapshot')) {
      return Response.json({ protocol_version: 1, rooms: [], messages: [], cursor: 'obsolete' });
    }
    assert.equal(url, session.baseUrl + '/.well-known/vibez');
    if (++discoveries === 1) return Response.json(fixture.discovery);
    signal = init!.signal!;
    return new Promise<Response>(resolve => { reply = resolve; });
  });
  const connecting = chat.connect();
  await drain();
  assert.equal(discoveries, 2);
  chat.suspend();
  assert.equal(signal.aborted, true);
  reply(Response.json(fixture.discovery));
  await connecting;
  assert.equal(await chat.store.state(), null);
  assert.deepEqual(chat.status, { online: false, error: null });
});

for (const paging of [true, false]) {
  test(`cancelled discovery cannot replace snapshot paging=${paging} on a later connection`, async t => {
    let finish!: (response: Response) => void;
    let requests = 0;
    const routes: string[] = [];
    const discovery = (snapshot_paging: boolean) => Response.json({
      ...fixture.discovery, capabilities: { ...fixture.discovery.capabilities, snapshot_paging },
    });
    const chat = runner(t, async url => {
      const path = new URL(String(url)).pathname;
      if (path === '/.well-known/vibez') {
        if (++requests === 1) return new Promise<Response>(resolve => { finish = resolve; });
        return discovery(paging);
      }
      routes.push(path);
      return Response.json({
        protocol_version: 1, rooms: [], messages: [], cursor: 'current',
        snapshot_id: 'fresh', page_index: 0, next: null,
      });
    });
    const obsolete = chat.connect();
    await drain();
    chat.suspend();
    await chat.transport.discover();
    finish(discovery(!paging));
    await obsolete;
    assert.equal((await chat.transport.snapshot()).cursor, 'current');
    assert.deepEqual(routes, [paging ? '/api/v1/sync/snapshots' : '/api/v1/sync/snapshot']);
  });
}
