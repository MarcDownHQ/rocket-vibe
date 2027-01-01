import assert from 'node:assert/strict';
import { test } from 'node:test';
import { gzipSync } from 'node:zlib';

import type { WebSocketLike } from '@rocket-vibe/provider-api/ddp';
import type { OutboxRow, OutboxStore } from '@rocket-vibe/provider-api/outbox';
import type { Session } from '@rocket-vibe/provider-api/session';
import { SyncEngine } from '@rocket-vibe/provider-api/sync';
import { memoryStore } from '@rocket-vibe/provider-api/testing';
import type { TransportUpload, UploadRow, UploadStore } from '@rocket-vibe/provider-api/uploads';
import { GRAPH, SPACES, SUBSTRATE, TeamsError, TeamsTokens, approved, retryAfter } from './auth.ts';
import { TeamsClient } from './client.ts';
import { gunzip, jsonOfBase64, pushedBody } from './gzip.ts';
import { createTeamsProvider, describeTeamsError, typingDue } from './index.ts';
import { Later } from './later.ts';
import { TeamsMessageActions, TeamsOutbox } from './outbox.ts';
import { TeamsRooms, TeamsSync, TeamsThreads, TeamsTranslator } from './sync.ts';
import { feedItems } from './threads.ts';
import { TeamsDirectory, applyState, conversationOf, listedChat, permalink, replyHtml, toSubscription } from './translate.ts';
import { TeamsTrouter, callPush, chatEvent, renewalPause, replyFrame } from './trouter.ts';
import { PIECE, numbered, storedName } from './upload.ts';
import { TeamsUploadQueue } from './uploads.ts';

type Doc = Record<string, unknown>;
type Call = { method: string; url: string; body: unknown; auth: string };
type Answer = { status?: number; body?: unknown; headers?: Record<string, string> } | 'throw';

const ID = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const ME = `8:orgid:${ID(1)}`, BOB = `8:orgid:${ID(2)}`, CAROL = `8:orgid:${ID(3)}`;
const RID = '19:group@thread.v2';
const PAIR = `19:${ID(1)}_${ID(2)}@unq.gbl.spaces`;
const CHAT = 'https://emea.ng.msg.teams.microsoft.com';
const GTMS = {
  chatServiceAfd: CHAT, chatSvcAggAfd: 'https://teams.microsoft.com/api/csa/emea', calling_trouterUrl: 'https://go.trouter.teams.microsoft.com/',
  calling_registrarUrl: 'https://teams.microsoft.com/registrar/prod', middleTier: 'https://teams.microsoft.com/api/mt/emea', unifiedPresence: 'https://presence.teams.microsoft.com',
};
const SESSION = {
  baseUrl: 'https://teams.microsoft.com', authToken: 'account', userId: ME, username: 'Me', kind: 'teams', siteUrl: null, teamsTenantId: ID(9), teamsRefresh: 'refresh',
} as Session;

/** Microsoft: the sign-in and authz answered unless `route` says otherwise; each token carries its audience and a number. */
function microsoft(route: (call: Call) => Answer | null) {
  const calls: Call[] = [];
  let minted = 0;
  const fetcher = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const headers = (init?.headers ?? {}) as Record<string, string>;
    const raw = typeof init?.body === 'string' ? init.body : '';
    const call: Call = {
      method: init?.method ?? 'GET', url: String(input), auth: headers.authorization ?? headers.authentication ?? headers['X-Skypetoken'] ?? '',
      body: /^[[{]/.test(raw) ? JSON.parse(raw) : raw,
    };
    calls.push(call);
    let answer = route(call);
    if (answer === null && call.url.includes('/oauth2/')) {
      const scope = new URLSearchParams(raw).get('scope')?.split('/.default')[0];
      answer = { body: { access_token: `${scope}#${++minted}`, expires_in: 3600 } };
    }
    if (answer === null && call.url.endsWith('/authz')) answer = { body: { tokens: { skypeToken: `skype#${++minted}`, expiresIn: 3600 }, regionGtms: GTMS } };
    if (answer === 'throw') throw new TypeError('network down');
    const { status = 404, body, headers: sent } = answer ?? {};
    return new Response(body === undefined ? null : typeof body === 'string' ? body : JSON.stringify(body), { status: answer?.status ?? (answer ? 200 : status), headers: sent });
  }) as typeof fetch;
  let refused = 0;
  const waits: number[] = [];
  const pause = async (ms: number) => { waits.push(ms); };
  const tokens = new TeamsTokens(SESSION, { fetch: fetcher, onRefused: () => { refused++; }, sleep: pause });
  const client = new TeamsClient(tokens, { fetch: fetcher, sleep: pause, me: ME, isChat: (rid) => !rid.endsWith('tacv2') });
  return { calls, client, tokens, fetcher, waits, refusals: () => refused, to: (part: string) => calls.filter((c) => c.url.includes(part)) };
}

const caught = async (work: Promise<unknown>): Promise<TeamsError> => {
  try { await work; } catch (e) { assert.ok(e instanceof TeamsError, String(e)); return e; }
  assert.fail('nothing was refused');
};

const message = (id: number, extra: Doc = {}): Doc => ({
  id: String(id), messagetype: 'Text', content: `m${id}`, imdisplayname: 'Bob', from: `${CHAT}/v1/users/ME/contacts/${BOB}`,
  composetime: new Date(id).toISOString(), version: String(id), ...extra,
});
const listed = (rid: string, last: number, extra: Doc = {}): Doc => ({ id: rid, threadProperties: { topic: 'Team lunch' }, lastMessage: message(last), ...extra });

function room(client: TeamsClient) {
  const memory = memoryStore();
  const rooms = new TeamsRooms(), threads = new TeamsThreads(), directory = new TeamsDirectory();
  const engine = new SyncEngine(memory.store, new TeamsTranslator(directory, ME, threads));
  const sync = new TeamsSync(client, rooms, threads, directory, ME);
  const held = (rid = RID) => [...memory.messages.values()].filter((m) => m.rid === rid).map((m) => Number(m.id.split('/').pop())).sort((a, b) => a - b);
  return { ...memory, rooms, engine, sync, held, directory };
}

const range = (from: number, to: number) => Array.from({ length: to - from + 1 }, (_, n) => from + n);
const page = (ids: number[], older?: string, extra: (id: number) => Doc = () => ({})): Answer =>
  ({ body: { messages: [...ids].reverse().map((id) => message(id, extra(id))), _metadata: older ? { backwardLink: `${CHAT}/v1/older/${older}` } : {} } });

const LEG = 'https://cc.teams.microsoft.com/leg';

for (const poll of [false, true]) {
  const ms = poll ? 45_000 : 15_000;
  test(`a calling ${poll ? 'poll' : 'POST'} aborts at ${ms} ms`, async t => {
    t.mock.timers.enable({ apis: ['setTimeout'] });
    const { tokens } = microsoft(() => null);
    const started = Promise.withResolvers<AbortSignal>();
    const client = new TeamsClient(tokens, { fetch: async (_, init) => {
      const signal = init!.signal!;
      started.resolve(signal);
      return new Promise<Response>((_, reject) => signal.addEventListener('abort', () => reject(new Error('aborted'))));
    } });
    const failure = caught(poll ? client.callingPoll(LEG, 'chain', 'poll') : client.callingPost(LEG, 'chain', 'post', {}));
    const signal = await started.promise;
    t.mock.timers.tick(ms - 1);
    assert.equal(signal.aborted, false);
    t.mock.timers.tick(1);
    assert.equal(signal.aborted, true);
    assert.equal((await failure).code, 'network');
  });
}

test('the 401 retry and reading its body share the original deadline', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const { tokens } = microsoft(() => null);
  const started = Promise.withResolvers<void>();
  const first = Promise.withResolvers<Response>();
  const reading = Promise.withResolvers<AbortSignal>();
  let count = 0;
  const client = new TeamsClient(tokens, { fetch: async (_, init) => {
    if (++count === 1) {
      started.resolve();
      return first.promise;
    }
    const response = new Response();
    response.text = () => {
      reading.resolve(init!.signal!);
      return new Promise(() => {});
    };
    return response;
  } });
  const result = caught(client.callingPost(LEG, 'chain', 'post', {}));
  await started.promise;
  t.mock.timers.tick(12_000);
  first.resolve(new Response(null, { status: 401 }));
  const signal = await reading.promise;
  t.mock.timers.tick(2999);
  assert.equal(signal.aborted, false);
  t.mock.timers.tick(1);
  assert.equal(signal.aborted, true);
  assert.equal((await result).code, 'network');
});

test('cancellation during token renewal prevents a late request from starting', async () => {
  const { tokens } = microsoft(() => null);
  const pending = Promise.withResolvers<string>();
  tokens.calling = () => pending.promise;
  const controller = new AbortController();
  let requests = 0;
  const client = new TeamsClient(tokens, { fetch: async () => { requests++; return new Response(); } });
  const failure = caught(client.callingPut(LEG, 'chain', 'put', {}, controller.signal));
  controller.abort();
  assert.equal((await failure).code, 'network');
  pending.resolve('late');
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(requests, 0);
});

for (const final of [200, 401]) {
  test(`calling renews a refused bearer once, second response ${final}`, async () => {
    let count = 0;
    const { client, to, refusals } = microsoft(call => call.url === LEG ? { status: ++count === 1 ? 401 : final } : null);
    const post = client.callingPost(LEG, 'chain', 'post', { keepAlive: {} });
    if (final === 401) assert.equal((await caught(post)).status, 401);
    else await post;
    const sent = to(LEG);
    assert.deepEqual(sent.map(c => c.auth), ['Bearer https://ic3.teams.office.com#1', 'Bearer https://ic3.teams.office.com#2']);
    assert.deepEqual(sent[0]!.body, sent[1]!.body);
    assert.equal(refusals(), 0);
  });
}

for (const final of [200, 404, 410, 401, 500]) {
  test(`a decline retries once with a fresh Skype token and handles ${final}`, async () => {
    let count = 0;
    const { client, to } = microsoft(call => call.url === LEG ? { status: ++count === 1 ? 401 : final } : null);
    const decline = client.declineCall(LEG);
    if (final === 401 || final === 500) assert.equal((await caught(decline)).status, final);
    else await decline;
    const sent = to(LEG);
    assert.equal(sent.length, 2);
    assert.ok(sent.every(c => c.method === 'DELETE' && c.auth.startsWith('skype#')));
    assert.notEqual(sent[0]!.auth, sent[1]!.auth);
    assert.deepEqual(sent[0]!.body, sent[1]!.body);
  });
}

// Sign-in and tokens

test('S1: another service refusing the refresh token leaves the account signed in', async () => {
  const { tokens, refusals } = microsoft((call) => (call.url.includes('/oauth2/') && String(call.body).includes('substrate') ? { status: 400, body: { error: 'interaction_required' } } : null));
  const error = await caught(tokens.bearer(SUBSTRATE));
  assert.deepEqual([error.rejectsSession, error.status, refusals()], [false, 400, 0]);
  assert.equal(describeTeamsError(error, true).rejectsSession, false);
  await tokens.bearer(GRAPH);
});

test('S1: the sign-in itself refused ends the session, once told', async () => {
  const { tokens, refusals } = microsoft((call) => (call.url.includes('/oauth2/') ? { status: 400, body: { error: 'invalid_grant' } } : null));
  const error = await caught(tokens.bearer(SPACES));
  assert.deepEqual([error.rejectsSession, refusals()], [true, 1]);
});

test('S2: authz refusing the tenant a licence is an error with its reason, not a dead session', async () => {
  const { tokens, refusals } = microsoft((call) => (call.url.endsWith('/authz') ? { status: 403, body: { errorCode: 'UserLicenseNotPresentForbidden', message: 'No licence' } } : null));
  const error = await caught(tokens.chat());
  assert.deepEqual([error.code, error.status, error.rejectsSession, refusals()], ['UserLicenseNotPresentForbidden', 403, false, 0]);
  assert.match(error.message, /No licence/);
});

test('S2: authz refusing a held bearer is asked again with a fresh one, and only then ends the session', async () => {
  let first = true;
  const once = microsoft((call) => (call.url.endsWith('/authz') && first ? (first = false, { status: 401 }) : null));
  assert.match((await once.tokens.chat()).skype, /^skype#/);
  assert.equal(new Set(once.to('/authz').map((c) => c.auth)).size, 2);

  const always = microsoft((call) => (call.url.endsWith('/authz') ? { status: 401 } : null));
  assert.equal((await caught(always.tokens.chat())).rejectsSession, true);
  assert.deepEqual([always.to('/authz').length, always.refusals()], [2, 1]);
});

test('authz is asked once for calls made together', async () => {
  const { tokens, to } = microsoft(() => null);
  await Promise.all([tokens.chat(), tokens.chat(), tokens.chat()]);
  assert.equal(to('/authz').length, 1);
});

test('S15: presence, search, profiles and files renew a refused bearer once', async () => {
  const seen = new Set<string>();
  const { client, refusals } = microsoft((call) => {
    if (call.url.includes('/oauth2/') || call.url.endsWith('/authz')) return null;
    const service = new URL(call.url).host + new URL(call.url).pathname;
    if (!seen.has(service)) { seen.add(service); return { status: 401 }; }
    return { body: call.url.includes('fetchShortProfile') ? { value: [{ mri: BOB }] } : [] };
  });
  await client.getPresence([BOB]);
  await client.search('x');
  assert.deepEqual(await client.profiles([BOB]), [{ mri: BOB }]);
  await client.downloadUrl('https://a.sharepoint.com/f');
  assert.equal(refusals(), 0);
  assert.ok(seen.size >= 4, [...seen].join(' '));
});

test('S16: a sign-in waiting for its approval outlives a cut and a busy answer', async () => {
  const claims = Buffer.from(JSON.stringify({ tid: ID(9), oid: ID(1), name: 'Me' })).toString('base64url');
  const answers: Answer[] = ['throw', { status: 429, headers: { 'retry-after': '40' } }, { status: 503 }, { body: { error: 'authorization_pending' } },
    { body: { id_token: `h.${claims}.s`, refresh_token: 'r', access_token: 'a' } }];
  let authz = 0;
  const { fetcher } = microsoft((call) => {
    if (call.url.endsWith('/authz')) return ++authz === 1 ? { status: 503 } : null;
    return call.url.includes('/organizations/') ? answers.shift() ?? null : null;
  });
  const waits: number[] = [];
  const session = await approved({ userCode: 'u', deviceCode: 'd', verificationUri: 'https://x', expiresIn: 900, interval: 5 }, () => false,
    { fetch: fetcher, sleep: async (ms) => { waits.push(ms / 1000); } });
  assert.equal(session.userId, ME);
  assert.deepEqual(waits.slice(0, 4), [5, 10, 40, 45]);
  assert.equal(authz, 2);
});

test('S21: a read waits out a short throttling, a long one and a post do not', async () => {
  let left = 2;
  const answers = microsoft((call) => (call.url.includes('/messages') ? (left-- > 0 ? { status: 429, headers: { 'retry-after': '2' } } : { body: {} }) : null));
  await answers.client.chat('GET', `${CHAT}/v1/messages`);
  assert.deepEqual(answers.waits, [2000, 2000]);

  const long = microsoft((call) => (call.url.includes('/messages') ? { status: 429, headers: { 'retry-after': '120' } } : null));
  const error = await caught(long.client.chat('GET', `${CHAT}/v1/messages`));
  assert.deepEqual([error.retryAfter, long.waits], [120, []]);

  const post = microsoft((call) => (call.url.includes('/messages') ? { status: 429, headers: { 'retry-after': '1' } } : null));
  await caught(post.client.chat('POST', `${CHAT}/v1/messages`, {}));
  assert.equal(post.to('/messages').length, 1);
  assert.equal(retryAfter(new Response(null)), null);
});

test('S11, S12: one unknown id does not cost the others their names, and other organisations are looked up', async () => {
  const { client, to } = microsoft((call) => {
    const asked = call.body as string[];
    if (call.url.includes('/fetchShortProfile')) return asked.includes(CAROL) ? { status: 400 } : { body: { value: asked.map((mri) => ({ mri, displayName: 'Bob' })) } };
    return call.url.endsWith('/fetchFederated') ? { body: { value: [{ mri: CAROL, displayName: 'Carol' }] } } : null;
  });
  const rows = await client.profiles([BOB, CAROL, '8:live:visitor', '28:bot']);
  assert.deepEqual(rows.map((r) => r.displayName), ['Bob', 'Carol']);
  assert.deepEqual(to('/fetchShortProfile')[0].body, [BOB, CAROL]);
  assert.deepEqual(to('/fetchFederated').map((c) => c.body), [[CAROL]]);
});

// Rooms

test('S14: a room list refused or cut forgets no room', async () => {
  let cut: Answer | null = null;
  const { client } = microsoft((call) => {
    if (call.url.includes('/api/csa/')) return { body: { chats: [{ id: PAIR, members: [], lastMessage: { id: '10' } }], teams: [] } };
    if (call.url.includes('/users/ME/conversations')) return cut ?? { body: { conversations: [listed(RID, 20)] } };
    return null;
  });
  const { sync, engine, rooms, purges } = room(client);
  await sync.catchUpGlobal(engine, () => false);
  cut = { status: 503 };
  await sync.catchUpGlobal(engine, () => false);
  await sync.reconcile(engine, () => false);
  assert.ok(rooms.entries.has(RID));
  assert.equal(purges.length, 0);
  cut = null;
  await sync.reconcile(engine, () => false);
  assert.deepEqual(purges.map((p) => p.alive.includes(RID)), [true]);
});

test('S7, S8, S17: a conversation update moves the horizon forward, marks unread and renames', () => {
  const entry = { id: RID, title: 'Old', isRead: false, consumptionHorizon: { originalArrivalTime: 50 }, lastMessage: { id: '100', messageType: 'Text', from: BOB, composeTime: new Date(100).toISOString() } };
  assert.equal(toSubscription(RID, entry, ME, null).unread, 1);
  const read = applyState(entry, { properties: { consumptionhorizon: '100;1;100' }, threadProperties: { topic: 'R&amp;D' }, members: [{ id: BOB }] });
  assert.deepEqual([toSubscription(RID, read, ME, null).unread, read.title, read.members], [0, 'R&D', [{ mri: BOB }]]);
  assert.deepEqual(applyState(read, { properties: { consumptionhorizon: '40;1;40' } }), read);
  const marked = applyState(read, { properties: { consumptionHorizonBookmark: '100;1;0' } });
  assert.equal(toSubscription(RID, marked, ME, null).unread, 1);
  assert.equal(toSubscription(RID, applyState(marked, { properties: { consumptionHorizonBookmark: '0;1;0' } }), ME, null).unread, 0);
});

test('S8: reading a chat marked unread clears the mark, though its horizon was sent already', async () => {
  const { client, to } = microsoft((call) => (call.url.includes('/properties') ? { body: {} } : null));
  const actions = new TeamsMessageActions(client, async () => {});
  await actions.markRead(RID, null, 100, {});
  assert.equal(await actions.markRead(RID, null, 100, {}), null);
  assert.equal(await actions.markRead(RID, null, 100, { markedUnread: true }), 100);
  assert.deepEqual(to('/properties').map((c) => new URL(c.url).searchParams.get('name')), ['consumptionhorizon', 'consumptionhorizon', 'consumptionHorizonBookmark']);
});

test('S9: a chat hidden in Teams shows again only for a message after it was hidden', () => {
  const chat = (extra: Doc) => ({ id: RID, lastMessage: { id: '100', messageType: 'Text', from: BOB, composeTime: new Date(100).toISOString() }, ...extra });
  const open = (extra: Doc) => toSubscription(RID, chat(extra), ME, null).open;
  assert.deepEqual([open({ hidden: true, hiddenTime: 200 }), open({ hidden: true, hiddenTime: 50 }), open({ hidden: true })], [false, true, true]);
  assert.deepEqual([open({ historyHiddenTime: 200 }), open({ historyHiddenTime: 50 })], [false, true]);
  assert.equal(listedChat(listed(RID, 100, { properties: { historyHiddenTime: '200' } }))?.historyHiddenTime, 200);
});

test('S10: an untitled group is named after the members read once', async () => {
  const { client, to } = microsoft((call) => {
    if (call.url.includes('/api/csa/')) return { body: { chats: [], teams: [] } };
    if (call.url.includes('/users/ME/conversations')) return { body: { conversations: [{ id: RID, threadProperties: {}, lastMessage: message(10) }] } };
    if (call.url.includes('/threads/')) return { body: { members: [{ id: ME }, { id: CAROL }] } };
    return call.url.includes('fetchShortProfile') ? { body: { value: [{ mri: CAROL, displayName: 'Carol' }] } } : null;
  });
  const { sync, engine, rooms: held, store } = room(client);
  const names: (string | null)[] = [];
  const upsert = store.upsertRoom;
  store.upsertRoom = async (r) => { names.push(r.displayName); await upsert(r); };
  await sync.catchUpGlobal(engine, () => false);
  await sync.catchUpGlobal(engine, () => false);
  assert.deepEqual(names, ['Carol', 'Carol']);
  assert.equal(to('/threads/').length, 1);
  assert.ok(held);
});

test('a resource is filed under itself, its conversation link or its thread link', () => {
  assert.equal(conversationOf({ id: RID }), RID);
  assert.equal(conversationOf({ id: '5', conversationLink: `${CHAT}/v1/users/ME/conversations/19%3Agroup%40thread.v2;messageid=4` }), RID);
  assert.equal(conversationOf({ conversationLink: `${CHAT}/v1/threads/${RID}?view=x` }), RID);
  assert.equal(conversationOf({ conversationLink: `${CHAT}/v1/users/ME/properties` }), null);
});

// History

test('S3: a page holding an old edited message neither ends the past nor hides what is above it', async () => {
  const { client } = microsoft((call) => {
    if (call.url.endsWith('/older/1')) return page(range(52, 101), '2');
    if (call.url.endsWith('/older/2')) return page(range(2, 51));
    return call.url.includes('/messages') ? page([1, ...range(102, 150)], '1', (id) => (id === 1 ? { version: '151' } : {})) : null;
  });
  const { sync, engine, held } = room(client);
  assert.equal((await sync.loadHistory(engine, RID)).oldest, 102);
  assert.deepEqual(await sync.loadHistory(engine, RID, new Date(1).toISOString()), { oldest: 52, movedBack: true });
  assert.deepEqual(await sync.loadHistory(engine, RID, new Date(1).toISOString()), { oldest: 2, movedBack: true });
  assert.deepEqual(held(), range(1, 150));
  assert.deepEqual(await sync.loadHistory(engine, RID, new Date(1).toISOString()), { oldest: null, movedBack: false });
});

test('S3, S4: a newest page past what is held replaces it, an old edit on it or not', async () => {
  let newest = page(range(1, 10));
  const { client } = microsoft((call) => (call.url.includes('/messages') ? newest : null));
  const { sync, engine, held } = room(client);
  await sync.loadHistory(engine, RID);
  newest = page([...range(151, 199), 200], 'x', (id) => (id === 151 ? { id: '5000', version: '5000' } : {}));
  await sync.catchUpRoom(engine, RID, () => false);
  assert.ok(!held().includes(10) && held().includes(152), held().join());
  newest = page(range(180, 229), 'y');
  await sync.loadHistory(engine, RID);
  assert.ok(held().includes(152));
});

test('S13: an empty page that links to an older one is followed', async () => {
  const { client } = microsoft((call) => {
    if (call.url.endsWith('/older/1')) return page([], '2');
    if (call.url.endsWith('/older/2')) return page([5, 6]);
    return call.url.includes('/messages') ? page([7, 8], '1') : null;
  });
  const { sync, engine, held } = room(client);
  await sync.loadHistory(engine, RID);
  await sync.loadHistory(engine, RID, new Date(7).toISOString());
  assert.deepEqual(held(), [5, 6, 7, 8]);
  const first = await sync.exportPage(RID, null);
  const second = await sync.exportPage(RID, first.next);
  assert.deepEqual([second.messages.length, second.next], [2, null]);
});

test('S18: a catch-up without a gap keeps the place paging had reached', async () => {
  const { client, to } = microsoft((call) => {
    if (call.url.endsWith('/older/1')) return page([5, 6], '2');
    if (call.url.endsWith('/older/2')) return page([3, 4]);
    if (call.url.includes('startTime')) return page([8, 9], '1');
    return call.url.includes('/messages') ? page([7, 8], '1') : null;
  });
  const { sync, engine, held } = room(client);
  await sync.loadHistory(engine, RID);
  await sync.loadHistory(engine, RID, new Date(7).toISOString());
  await sync.catchUpRoom(engine, RID, () => false);
  await sync.loadHistory(engine, RID);
  await sync.loadHistory(engine, RID, new Date(5).toISOString());
  assert.deepEqual(held(), range(3, 9));
  assert.equal(to('/older/1').length, 1);
});

test('S19: a thread longer than a page is read whole', async () => {
  const channel = '19:c@thread.tacv2';
  const reply = (id: number) => ({ conversationLink: `${CHAT}/v1/users/ME/conversations/${channel};messageid=1`, id: String(id) });
  const { client } = microsoft((call) => {
    if (call.url.endsWith('/older/1')) return page(range(2, 51), undefined, reply);
    if (decodeURIComponent(call.url).includes(';messageid=1/messages')) return page(range(52, 101), '1', reply);
    return call.url.includes('/messages/1') ? { body: message(1) } : null;
  });
  const { sync, engine, held } = room(client);
  await sync.loadThread(engine, `${channel}/1`);
  assert.deepEqual(held(channel), range(1, 101));
});

test('S20: a feed activity sent as JSON text is read like an object', () => {
  const activity = { activityType: 'reply', sourceThreadId: '19:c@thread.tacv2', sourceReplyChainId: '1', sourceMessageId: '2', activityTimestamp: '2026-12-01T10:00:00Z', sourceUserId: BOB };
  const feed = (value: unknown) => ({ messages: [{ properties: { activity: value } }] });
  assert.equal(feedItems(feed(activity)).length, 1);
  assert.deepEqual(feedItems(feed(JSON.stringify(activity))), feedItems(feed(activity)));
  assert.deepEqual(feedItems(feed('{')), []);
});

// Live updates

class Socket implements WebSocketLike {
  static opened: Socket[] = [];
  readonly sent: string[] = [];
  readonly url: string;
  onopen: WebSocketLike['onopen'] = null;
  onmessage: WebSocketLike['onmessage'] = null;
  onclose: WebSocketLike['onclose'] = null;
  onerror: WebSocketLike['onerror'] = null;
  constructor(url: string) {
    this.url = url;
    Socket.opened.push(this);
    setTimeout(() => this.onmessage?.({ data: '1::' }));
  }
  send(data: string): void { this.sent.push(data); }
  close(): void {}
  push(resourceType: string, resource: Doc): void {
    this.onmessage?.({ data: `3:1::${JSON.stringify({ id: 1, body: JSON.stringify({ resourceType, resource }) })}` });
  }
}

const trouterAnswers = (call: Call): Answer | null => {
  if (call.url.includes('/v4/a')) return { body: { socketio: 'https://s.trouter.teams.microsoft.com/', surl: 'https://f.trouter.teams.microsoft.com/v4/f/1/', connectparams: {}, ttl: '3600' } };
  if (call.url.includes('socket.io/1/')) return { body: 'sid:40:40:websocket' };
  return call.url.includes('/registrar/') ? { status: 202 } : null;
};
const tick = (ms = 5) => new Promise((resolve) => setTimeout(resolve, ms));

/** A whole provider, its chat socket open and its events stored. */
async function connected(route: (call: Call) => Answer | null, t: { after(fn: () => void): void }) {
  const real = globalThis.WebSocket;
  Socket.opened = [];
  globalThis.WebSocket = Socket as unknown as typeof WebSocket;
  const service = microsoft((call) => route(call) ?? trouterAnswers(call));
  const provider = createTeamsProvider(SESSION, { onTokenRejected: null }, () => 'row', { fetch: service.fetcher });
  t.after(() => { provider.listener.close(); globalThis.WebSocket = real; });
  const memory = memoryStore();
  const engine = new SyncEngine(memory.store, provider.translator);
  let stored = Promise.resolve();
  provider.listener.onEvent((event) => { stored = stored.then(() => engine.apply(event)); });
  await provider.catchUpGlobal(engine, () => false);
  await provider.listener.connect('');
  const push = async (name: string, resource: Doc) => { Socket.opened[0].push(name, resource); await tick(20); await stored; };
  const held = () => [...memory.messages.values()].map((m) => Number(m.id.split('/').pop())).sort((a, b) => a - b);
  return { ...service, ...memory, provider, engine, push, held };
}

const lists = (last: () => number, extra: Doc = {}) => (call: Call): Answer | null => {
  if (call.url.includes('/api/csa/')) return { body: { chats: [], teams: [] } };
  if (call.url.includes('/users/ME/conversations?')) return { body: { conversations: [listed(RID, last(), extra)] } };
  return null;
};
const link = { conversationLink: `${CHAT}/v1/users/ME/conversations/${RID}` };

test('RT-1: a consumption horizon push neither empties the preview nor marks the room unread', async (t) => {
  const { push, rooms, subscriptions } = await connected(lists(() => 100, { properties: { consumptionhorizon: '100;1;100' } }), t);
  await push('NewMessage', { ...link, messagetype: 'ThreadActivity/MemberConsumptionHorizonUpdate', from: `${CHAT}/v1/threads/${RID}`, content: '{}' });
  await push('NewMessage', { ...link, id: '101', messagetype: 'ThreadActivity/MemberConsumptionHorizonUpdate', from: `${CHAT}/v1/threads/${RID}`, content: '{}' });
  assert.equal(rooms.get(RID)?.lastMessage, 'm100');
  assert.equal(subscriptions.get(RID)?.unread, 0);
});

test('RT-10: a message pushed late does not take the preview back', async (t) => {
  const { push, rooms, held } = await connected(lists(() => 100), t);
  await push('NewMessage', message(90, link));
  assert.equal(rooms.get(RID)?.lastMessage, 'm100');
  assert.deepEqual(held(), [90]);
});

test('S4: a push for a room that missed messages reads them first', async (t) => {
  let last = 10;
  const lister = lists(() => last);
  const { push, held, provider, engine, to } = await connected((call) => {
    if (call.url.includes('startTime=10&') || call.url.endsWith('startTime=10')) return page(range(10, 30));
    return lister(call) ?? (call.url.includes('/messages') ? page(range(1, 10)) : null);
  }, t);
  await provider.loadHistory(engine, RID, 'd');
  last = 30;
  await provider.catchUpGlobal(engine, () => false);
  await push('NewMessage', message(31, link));
  assert.deepEqual(held(), range(1, 31));
  await push('NewMessage', message(32, link));
  assert.equal(to('startTime=10').length, 1);
});

test('S7, S17: a room read or renamed elsewhere follows, a new one is listed', async (t) => {
  const other = '19:new@thread.v2';
  const lister = lists(() => 100);
  const { push, rooms, subscriptions } = await connected((call) => {
    const url = decodeURIComponent(call.url);
    if (url.includes(`/conversations/${other}?`)) return { body: listed(other, 50, { threadProperties: { topic: 'Fresh' } }) };
    if (url.includes(`/conversations/${RID}?`)) return { body: { id: RID, threadProperties: { topic: 'Renamed' } } };
    return lister(call);
  }, t);
  assert.equal(subscriptions.get(RID)?.unread, 1);
  await push('ConversationUpdate', { id: RID, properties: { consumptionhorizon: '100;1;100' } });
  assert.equal(subscriptions.get(RID)?.unread, 0);
  await push('ThreadUpdate', { id: RID });
  assert.equal(rooms.get(RID)?.displayName, 'Renamed');
  await push('ConversationUpdate', { id: other });
  assert.equal(rooms.get(other)?.displayName, 'Fresh');
});

const trouter = (service: ReturnType<typeof microsoft>, expand = async () => [] as never[]) =>
  new TeamsTrouter(service.tokens, expand, { fetch: service.fetcher, createSocket: (url) => new Socket(url) });

test('RT-2, S5: Trouter refusing the Skype token gets a fresh one, at each step', async () => {
  for (const step of ['/v4/a', 'socket.io/1/', '/registrar/']) {
    let refuse = true;
    const service = microsoft((call) => (refuse && call.url.includes(step) ? (refuse = false, { status: 401 }) : trouterAnswers(call)));
    const live = trouter(service);
    await live.connect();
    live.close();
    assert.equal(new Set(service.to(step).slice(0, 2).map((c) => c.auth)).size, 2, step);
  }
});

test('RT-11: a push during the registration counts, a socket lost during it is not taken for open', async () => {
  const seen: string[] = [];
  const service = microsoft((call) => {
    if (call.url.includes('/registrar/')) Socket.opened.at(-1)?.push('NewMessage', message(5, link));
    return trouterAnswers(call);
  });
  const live = trouter(service, async () => { seen.push('pushed'); return []; });
  await live.connect();
  await tick();
  live.close();
  assert.equal(seen[0], 'pushed');

  const lost = trouter(microsoft((call) => {
    if (call.url.includes('/registrar/')) Socket.opened.at(-1)?.onclose?.({});
    return trouterAnswers(call);
  }));
  let losses = 0;
  lost.onLoss(() => { losses++; });
  assert.equal((await caught(lost.connect())).code, 'trouter_closed');
  assert.deepEqual([lost.state, losses], ['closed', 0]);
});

test('RT-6: a renewal that fails is tried again while the registration lives', () => {
  assert.equal(renewalPause(null, 5_000, 1_200_000), 5_000);
  assert.equal(renewalPause(90, 5_000, 1_200_000), 90_000);
  assert.equal(renewalPause(null, 5_000, 60_000), null);
});

test('RT-3: an answer carries back what the request named itself with', () => {
  const frame = JSON.parse(replyFrame({ id: 7, headers: { 'Trouter-Request': 'own', 'ms-cv': 'cv.1', 'X-Microsoft-Skype-Chain-ID': 'chain' } })!.slice(4)) as { headers: Doc };
  assert.deepEqual(frame.headers, { 'trouter-request': 'own', 'trouter-client': '{"cd":0}', 'MS-CV': 'cv.1.0', 'X-Microsoft-Skype-Chain-ID': 'chain' });
  const bare = JSON.parse(replyFrame({ id: 7 })!.slice(4)) as { headers: Doc };
  assert.equal(bare.headers['trouter-request'], '{"id":7,"src":"rv"}');
});

test('an acceptance without an HTTP link gets its callback links in the reply', () => {
  const request = { id: 8, url: 'https://t/me/callAgent/e/r/call/acceptance/', headers: { 'x-microsoft-skype-message-id': 'msg' } };
  const respond = (body: unknown) => JSON.parse(replyFrame({ ...request, body })!.slice(4)) as { headers: Doc; body: string };
  const inline = respond(gzipSync(JSON.stringify({ callAcceptance: {} })).toString('base64'));
  assert.equal(inline.headers['X-Microsoft-Skype-Message-ID'], 'msg');
  assert.equal(inline.headers['Content-Type'], 'application/json');
  const ack = JSON.parse(inline.body) as { callAcceptanceAcknowledgement: { links: Doc } };
  assert.equal(ack.callAcceptanceAcknowledgement.links.mediaRenegotiation, 'https://t/me/callAgent/e/r/call/mediaRenegotiation/');
  for (const key of ['acknowledgement', 'mediaAcknowledgement']) {
    assert.equal(respond({ callAcceptance: { links: { [key]: 'https://cc/ack' } } }).body, '');
  }
  assert.equal(respond({ mediaAnswer: {} }).body, '');
});

test('RT-4: zipped pushes are read, by their header or their first bytes', () => {
  const body = { resourceType: 'NewMessage', resource: { id: '1', content: 'é'.repeat(4000) + Math.random() } };
  for (const options of [{ level: 9 }, { level: 0 }, { strategy: 4 }]) {
    const zipped = gzipSync(JSON.stringify(body), options).toString('base64');
    assert.deepEqual(pushedBody({ body: zipped }), body);
    assert.equal(chatEvent({ body: zipped, headers: { 'x-microsoft-skype-content-encoding': 'GZIP' } })?.name, 'NewMessage');
  }
  const noise = Uint8Array.from({ length: 60_000 }, (_, n) => (n * n * 31) & 0xff);
  assert.deepEqual(gunzip(gzipSync(noise)), noise);
  assert.equal(gunzip(gzipSync(noise).subarray(0, 40)), null);
  assert.equal(gunzip(gzipSync(new Uint8Array(3 << 20))), null);
  assert.equal(jsonOfBase64('H4sIxx'), null);
  assert.deepEqual(pushedBody({ body: '{"a":1}' }), { a: 1 });
});

test('RT-14: a ring described in the zipped part rings', () => {
  const ring = { callNotification: { from: { id: BOB, displayName: 'Bob' } }, debugContent: { callId: 'c' } };
  const push = callPush({ body: { evt: 107, cp: gzipSync(JSON.stringify(ring)).toString('base64') } });
  assert.deepEqual(push?.kind === 'ring' && [push.callId, push.callerName], ['c', 'Bob']);
});

// Sending

function outbox(client: TeamsClient, extra: Partial<ConstructorParameters<typeof TeamsOutbox>[0]> = {}) {
  const rows: OutboxRow[] = [];
  const failed: string[] = [], shown: string[] = [];
  const store: OutboxStore = {
    enqueueMessage: async (m) => void rows.push({ id: m.id, rid: m.rid, text: m.text, threadId: m.threadId, status: 'pending', attempts: 0, createdAt: m.ts }),
    listToSend: async () => rows.filter((r) => r.status === 'pending'),
    markFailed: async (id, error) => { failed.push(error); rows.find((r) => r.id === id)!.status = 'failed'; },
    rearm: async () => {},
    deleteOutbox: async (id) => void rows.splice(rows.findIndex((r) => r.id === id), 1),
    upsertMessage: async (m) => void shown.push(m.id),
    deleteOptimisticMessage: async () => {},
    roomEncrypted: async () => false,
  };
  const queue = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: { id: ME, username: 'Me' }, generateId: () => 'aa', ingest: async () => {}, retryUnit: 5, ...extra });
  return { queue, rows, failed, shown };
}

test('OUT-2: a message Teams throttled goes again by itself', async () => {
  let throttled = 2;
  const { client, calls } = microsoft((call) => {
    if (!call.url.includes('/messages')) return null;
    if (call.method !== 'POST') return { body: { messages: [] } };
    return throttled-- > 0 ? { status: 429, headers: { 'retry-after': '3' } } : { status: 201, body: { OriginalArrivalTime: 5 } };
  });
  const { queue, rows, failed, shown } = outbox(client);
  await queue.send(RID, 'hello');
  assert.deepEqual([rows.length, failed.length], [1, 0]);
  for (let n = 0; n < 50 && rows.length > 0; n++) await tick(10);
  assert.deepEqual([shown, failed], [[`${RID}/5`], []]);
  assert.equal(calls.filter((c) => c.method === 'POST' && c.url.includes('/messages')).length, 3);
});

test('a pass put off waits for the connection, not on its own while it is gone', async () => {
  let runs = 0, online = false;
  const later = new Later(() => { runs++; }, () => online, 1);
  later.again(null);
  await tick(15);
  assert.equal(runs, 0);
  online = true;
  later.again(null);
  later.done();
  await tick(15);
  assert.equal(runs, 0);
});

test('OUT-3: typing is said once every 20 seconds and room, never in a channel', () => {
  const typed = new Map<string, number>();
  const said = [[RID, true, 0], [RID, true, 19_000], [PAIR, true, 19_000], [RID, true, 20_000], [RID, false, 21_000], [RID, false, 22_000], ['19:c@thread.tacv2', true, 0]] as const;
  assert.deepEqual(said.map(([rid, active, now]) => typingDue(typed, rid, active, now)), [true, false, true, true, true, false, false]);
});

test('OUT-7: a message without content can be given one, a missing one cannot be read', () => {
  assert.equal(replyHtml({ content: '', messagetype: 'RichText/Html' }), '');
  assert.equal(replyHtml({ messagetype: 'RichText/Html' }), null);
});

test('OUT-14: a send answered with only its location is delivered under it', async () => {
  const { client } = microsoft((call) => {
    if (!call.url.includes('/messages')) return null;
    return call.method === 'POST' ? { status: 201, headers: { location: `${CHAT}/v1/users/ME/conversations/x/messages/77` } } : { body: { messages: [] } };
  });
  const { queue, shown, failed } = outbox(client);
  await queue.send(RID, 'hello');
  assert.deepEqual([shown, failed], [[`${RID}/77`], []]);
});

test('an edit right after the send waits for Teams to know the message', async () => {
  const now = Date.now();
  let known = false;
  const { client, calls } = microsoft((call) => {
    if (!call.url.includes(`/messages/${now}`)) return null;
    if (call.method === 'PUT') return { body: {} };
    if (known) return { body: message(now) };
    known = true;
    return { status: 404 };
  });
  await new TeamsMessageActions(client, async () => {}).edit(RID, `${RID}/${now}`, 'fixed');
  assert.equal(calls.filter((c) => c.method === 'PUT').length, 1);
});

// Files

const DRIVE = 'https://graph.microsoft.com/v1.0/drives/D/items';

function files(rid: string, options: { size?: number; route?: (call: Call) => Answer | null; put?: (url: string, headers: Record<string, string>, n: number) => { status: number; body?: unknown } } = {}) {
  const puts: { url: string; headers: Record<string, string>; part?: { start: number; end: number } }[] = [];
  const service = microsoft((call) => options.route?.(call) ?? (() => {
    if (call.url.includes('/me/drive/root:/')) return { body: { id: 'F', parentReference: { driveId: 'D' } } };
    if (call.url.startsWith(`${DRIVE}/I?`)) return { body: { id: 'I', name: 'a 1.pdf', webUrl: 'https://x-my.sharepoint.com/a%201.pdf', sharepointIds: { siteUrl: 'https://x-my.sharepoint.com', listItemUniqueId: 'U' } } };
    if (call.url.endsWith('/invite')) return { body: {} };
    if (call.url.includes('/messages')) return call.method === 'POST' ? { status: 201, body: { OriginalArrivalTime: 5 } } : { body: { messages: [] } };
    return null;
  })());
  const rows = new Map<string, UploadRow>();
  const failed: string[] = [];
  const store: UploadStore = {
    insert: async (row) => void rows.set(row.id, { ...row, status: 'pending', fileId: null }),
    listToSend: async () => [...rows.values()].filter((r) => r.status === 'pending'),
    claim: async (id) => { const row = rows.get(id)!; row.status = 'sending'; return true; },
    rearmInFlight: async () => {},
    rearm: async (id) => { rows.get(id)!.status = 'pending'; },
    recordFileId: async (id, fileId) => { rows.get(id)!.fileId = fileId; },
    fileAlreadyPosted: async () => false,
    markFailed: async (id, error) => { rows.get(id)!.status = 'failed'; failed.push(error); },
    delete: async (id) => void rows.delete(id),
  };
  const transport: TransportUpload = async (url, headers, file) => {
    puts.push({ url, headers, part: file.part });
    const { status, body = { id: 'I' } } = options.put?.(url, headers, puts.length) ?? { status: 201 };
    return { status, body: JSON.stringify(body) };
  };
  const queue = new TeamsUploadQueue({
    store, client: service.client, transport, directory: new TeamsDirectory(), me: ME, generateId: () => 'bb', ingest: async () => {},
    fileSize: async () => options.size ?? 10, groupChat: () => true, retryUnit: 2,
  });
  const send = (name = 'a.pdf', caption?: string) => queue.send(rid, { uri: 'file:///a', name, type: 'application/pdf', size: null }, caption);
  const settled = async () => { for (let n = 0; n < 60 && [...rows.values()].some((r) => r.status !== 'failed'); n++) await tick(10); };
  const posts = () => service.calls.filter((c) => c.method === 'POST' && c.url.includes('/messages')).map((c) => c.body as Doc);
  return { ...service, puts, rows, failed, send, settled, posts };
}

test('OUT-1, OUT-12: a file is stored beside one of its name, and posted as the item Microsoft made', async () => {
  const { send, puts, posts, failed } = files(PAIR);
  await send('a: b?.pdf');
  assert.equal(puts[0].url, `${DRIVE}/F:/a_%20b_.pdf:/content?@microsoft.graph.conflictBehavior=rename`);
  const [file] = JSON.parse((posts()[0].properties as Doc).files as string) as Doc[];
  assert.deepEqual([file.title, file.fileName, file.objectUrl, failed], ['a: b?.pdf', 'a 1.pdf', 'https://x-my.sharepoint.com/a%201.pdf', []]);
  assert.deepEqual(['CON.txt', '~$x', 'x. ', '.lock', 'a_vti_b', 'é.txt'].map(storedName), ['_CON.txt', '_~$x', 'x', '_.lock', 'a_vti-b', 'é.txt']);
  assert.deepEqual([numbered('a.b.pdf', 0), numbered('a.b.pdf', 2), numbered('Makefile', 1), numbered('.env', 1)], ['a.b.pdf', 'a.b 2.pdf', 'Makefile 1', '.env 1']);
});

test('OUT-4: a big file goes up in pieces, resumes after a cut and never takes a used name', async () => {
  const size = 2 * PIECE + 10;
  const session = 'https://x-my.sharepoint.com/session';
  const { send, puts, calls, posts, failed } = files(PAIR, {
    size,
    route: (call) => {
      if (call.url === `${DRIVE}/F:/a.pdf?$select=id`) return { body: { id: 'old' } };
      if (call.url === `${DRIVE}/F:/a%201.pdf?$select=id`) return { status: 404 };
      if (call.url.endsWith('/createUploadSession')) return { body: { uploadUrl: session } };
      return call.url === session ? { body: { nextExpectedRanges: [`${PIECE}-`] } } : null;
    },
    put: (_url, _headers, n) => (n === 2 ? { status: 0 } : n < 4 && n !== 3 ? { status: 202, body: { nextExpectedRanges: [`${n * PIECE}-`] } } : n === 3 ? { status: 202, body: { nextExpectedRanges: [`${2 * PIECE}-`] } } : { status: 201 }),
  });
  await send();
  assert.deepEqual(puts.map((p) => p.headers['content-range']), [
    `bytes 0-${PIECE - 1}/${size}`, `bytes ${PIECE}-${2 * PIECE - 1}/${size}`, `bytes ${PIECE}-${2 * PIECE - 1}/${size}`, `bytes ${2 * PIECE}-${size - 1}/${size}`,
  ]);
  assert.deepEqual(puts[3].part, { start: 2 * PIECE, end: size });
  assert.ok(puts.every((p) => p.url === session && p.headers.authorization === undefined));
  assert.ok(calls.filter((c) => c.url === session).every((c) => c.auth === ''));
  assert.ok(calls.some((c) => c.url === `${DRIVE}/F:/a%201.pdf:/createUploadSession`));
  assert.deepEqual([posts().length, failed], [1, []]);
});

test('OUT-2: a file put off goes again by itself, uploaded once', async () => {
  let refused = 0;
  const { send, settled, puts, posts, rows, failed } = files(PAIR, {
    put: (_url, _headers, n) => ({ status: n === 1 ? 429 : 201 }),
    route: (call) => (call.method === 'POST' && call.url.includes('/messages') && refused++ === 0 ? { status: 503 } : null),
  });
  await send();
  await settled();
  assert.deepEqual([puts.length, posts().length, rows.size, failed], [2, 2, 0, []]);
});

test('OUT-8: a caption keeps the quote it answers and names everyone', async () => {
  const { send, posts } = files(RID, {
    route: (call) => {
      if (call.url.includes('/threads/')) return { body: { members: [] } };
      return call.method === 'GET' && /\/messages\/5\?/.test(call.url) ? { body: message(5) } : null;
    },
  });
  await send('a.pdf', `[ ](${permalink(RID, '5')}) @Everyone look`);
  const [sent] = posts();
  assert.match(String(sent.content), /itemtype="http:\/\/schema\.skype\.com\/Reply"/);
  assert.match(String((sent.properties as Doc).mentions), /everyone/);
});

test('OUT-9: a file may open a one-to-one chat, and my own notes are shared with nobody', async () => {
  let exists = false;
  const { send, posts, to, failed } = files(PAIR, {
    route: (call) => {
      if (call.method === 'POST' && call.url.endsWith('/v1/threads')) { exists = true; return { status: 201 }; }
      return call.url.includes('/messages') && !exists ? { status: 404 } : null;
    },
  });
  await send();
  assert.deepEqual([posts().length, to('/v1/threads/').length, failed], [2, 0, []]);
  assert.deepEqual((to('/invite')[0].body as Doc).recipients, [{ objectId: ID(2) }]);

  const notes = files('48:notes');
  await notes.send();
  assert.deepEqual([notes.posts().length, notes.to('/invite').length, notes.failed], [1, 0, []]);
});

test('OUT-10: a file reaches the members Microsoft can share it with, and fails when there are none', async () => {
  const roster = (call: Call, known: string[]): Answer | null => {
    if (call.url.includes('/threads/')) return { body: { members: [{ id: ME }, { id: BOB }, { id: CAROL }] } };
    if (!call.url.endsWith('/invite')) return null;
    return ((call.body as Doc).recipients as { objectId: string }[]).every((r) => known.includes(r.objectId)) ? { body: {} } : { status: 400 };
  };
  const some = files(RID, { route: (call) => roster(call, [ID(2)]) });
  await some.send();
  assert.deepEqual([some.to('/invite').length, some.posts().length, some.failed], [3, 1, []]);
  const none = files(RID, { route: (call) => roster(call, []) });
  await none.send();
  assert.deepEqual([none.posts().length, none.failed.length], [0, 1]);
});

