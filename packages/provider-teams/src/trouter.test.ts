import assert from 'node:assert/strict';
import { mock, test, type TestContext } from 'node:test';

import type { WebSocketLike } from '@rocket-vibe/provider-api/ddp';
import type { TeamsTokens } from './auth.ts';
import { TeamsTrouter, callsPause } from './trouter.ts';

type Socket = { kind: 'chat' | 'calls'; name: string; ws: WebSocketLike; closed: boolean };

/** A Teams account on a fake Trouter naming each socket `chat1`, `calls1`, `calls2`... */
function account(t: TestContext, ttl?: number) {
  mock.timers.enable({ apis: ['setTimeout', 'setInterval', 'Date'] });
  const asked: { kind: 'chat' | 'calls'; at: number }[] = [], registered: string[] = [], sockets: Socket[] = [];
  const refused = { chat: false, calls: false };
  const heartbeats: string[] = [], silent = { now: false };
  const fetcher = (async (url: string, init?: RequestInit) => {
    if (url.includes('/v4/a')) {
      const kind = url.includes('SkypeSpaces') ? 'calls' as const : 'chat' as const;
      asked.push({ kind, at: Date.now() });
      if (refused[kind]) return new Response(null, { status: 503 });
      const name = `${kind}${asked.filter((a) => a.kind === kind).length}`;
      return Response.json({
        socketio: `https://${name}.trouter.teams.microsoft.com/`, surl: `https://${name}-f.trouter.teams.microsoft.com/v4/f/`,
        connectparams: {}, ttl: name === 'calls1' ? ttl : undefined,
      });
    }
    if (url.includes('socket.io/1/')) return new Response('sid1:40:40:websocket');
    registered.push(/https:\/\/(\w+)-f\./.exec(String(init?.body))![1]!);
    return new Response(null, { status: 202 });
  }) as typeof fetch;
  const routes = { trouter: 'https://go.trouter.teams.microsoft.com/', registrar: 'https://teams.microsoft.com/registrar/prod/V2/registrations' };
  const trouter = new TeamsTrouter({ chat: async () => ({ skype: 's', routes }), forgetSkype: () => {} } as unknown as TeamsTokens, async () => [], {
    fetch: fetcher, random: () => 0,
    createSocket: (url) => {
      const name = /\/\/(\w+)\./.exec(url)![1]!;
      const ws: WebSocketLike = { send: (data) => { if (data === '2::') heartbeats.push(name); if (data === '2::' && !silent.now) setImmediate(() => ws.onmessage?.({ data: '5:::{"name":"trouter.noop"}' })); }, close: () => { socket.closed = true; }, onopen: null, onmessage: null, onclose: null, onerror: null };
      const socket: Socket = { kind: name.startsWith('chat') ? 'chat' : 'calls', name, ws, closed: false };
      sockets.push(socket);
      setImmediate(() => ws.onmessage?.({ data: '1::' }));
      return ws;
    },
  });
  t.after(() => { trouter.close(); mock.timers.reset(); });
  const settle = async () => { for (let i = 0; i < 30; i++) await new Promise((resolve) => setImmediate(resolve)); };
  /** Lets `ms` pass, a step at a time. */
  const pass = async (ms: number, step = 500) => {
    for (let left = ms; left > 0; left -= step) { mock.timers.tick(Math.min(step, left)); await settle(); }
  };
  const drop = async (name: string) => { sockets.find((s) => s.name === name)!.ws.onclose?.({}); await settle(); };
  const asks = (kind: 'chat' | 'calls') => asked.filter((a) => a.kind === kind).map((a) => a.at);
  const connect = async () => { const done = trouter.connect(); await settle(); await done; await settle(); };
  return { trouter, heartbeats, silent, asks, registered, sockets, refused, pass, drop, connect };
}

test('each wait before the calls socket is asked for again is longer, the first one at most a second', () => {
  assert.deepEqual([0, 1, 2, 3, 4, 5, 9].map((n) => callsPause(n, 0)), [0, 2000, 4000, 8000, 15_000, 30_000, 30_000]);
  assert.deepEqual([0, 1, 5].map((n) => callsPause(n, 1)), [1000, 2400, 36_000]);
});

test('a lost calls socket is asked for again at once, then ever later, the chat one untouched', async (t) => {
  const { trouter, asks, refused, pass, drop, connect } = account(t);
  await connect();
  await pass(60_000);
  refused.calls = true;
  const lost = Date.now();
  await drop('calls1');
  const said: boolean[] = [];
  trouter.onCallsLost(() => said.push(trouter.callsLost()));
  await pass(29_500);
  assert.deepEqual(said, []);
  await pass(1000);
  const waits = asks('calls').slice(1).map((at, n, all) => at - (n === 0 ? lost : all[n - 1]!));
  assert.ok(waits[0]! <= 1000);
  assert.deepEqual(waits.slice(1), [2000, 4000, 8000, 15_000]);
  assert.deepEqual(said, [true]);
  refused.calls = false;
  await pass(30_000);
  assert.deepEqual(said, [true, false]);
  assert.equal(asks('chat').length, 1);
  await pass(60_000);
  const again = Date.now(), before = asks('calls').length;
  await drop('calls7');
  await pass(1000);
  assert.ok(asks('calls').length > before && asks('calls')[before]! - again <= 1000);
});

test('a calls socket about to end closes once the next one is registered', async (t) => {
  const { trouter, registered, sockets, pass, connect } = account(t, 600);
  let losses = 0;
  trouter.onLoss(() => { losses += 1; });
  trouter.onCallsLost(() => { losses += 1; });
  await connect();
  await pass(539_000, 10_000);
  assert.equal(registered.at(-1), 'calls1');
  await pass(1500);
  assert.equal(registered.at(-1), 'calls2');
  assert.deepEqual(sockets.map((s) => [s.name, s.closed]), [['chat1', false], ['calls1', false], ['calls2', false]]);
  await pass(1000);
  assert.equal(sockets[1]!.closed, true);
  await pass(120_000, 10_000);
  assert.equal(registered.at(-1), 'calls2', 'the old address was registered again');
  assert.equal(losses, 0);
});

test('a closed socket has no address, and calls go on ringing while the chat one is away', async (t) => {
  const { trouter, sockets, pass, drop, connect } = account(t);
  await connect();
  assert.match(trouter.presenceRoute()!.uri, /chat1-f/);
  await drop('chat1');
  assert.equal(trouter.presenceRoute(), null);
  assert.equal(sockets.find((s) => s.name === 'calls1')!.closed, false);
  await connect();
  assert.match(trouter.presenceRoute()!.uri, /chat2-f/);
  assert.equal(sockets.filter((s) => s.kind === 'calls').length, 1);
  trouter.close();
  assert.ok(sockets.filter((s) => s.kind === 'calls').every((s) => s.closed));
  await pass(60_000, 10_000);
  assert.equal(sockets.length, 3, 'asked for again once closed on purpose');
});

test('asked to prove itself, a silent socket is closed within seconds and one that answers is kept', async (t) => {
  const { trouter, heartbeats, silent, asks, pass, sockets, connect } = account(t);
  let losses = 0;
  trouter.onLoss(() => { losses += 1; });
  await connect();
  const before = heartbeats.length;
  const kept = trouter.checkAlive();
  assert.deepEqual(heartbeats.slice(before).sort(), ['calls1', 'chat1']);
  await pass(500);
  assert.equal(await kept, true);
  await pass(5000);
  assert.deepEqual([losses, sockets.length], [0, 2]);
  silent.now = true;
  const proof = trouter.checkAlive();
  void trouter.checkAlive();
  await pass(3500);
  assert.equal(losses, 0);
  await pass(500);
  assert.equal(await proof, false);
  assert.deepEqual([losses, trouter.state], [1, 'closed']);
  await pass(1000);
  assert.equal(asks('calls').length, 2, 'the calls socket was left dead');
  assert.equal(await trouter.checkAlive(), false);
});
