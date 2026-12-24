import assert from 'node:assert/strict';
import { test } from 'node:test';

import { SyncEngine } from '@rocket-vibe/provider-api/sync';
import { memoryStore } from '@rocket-vibe/provider-api/testing';
import { SlackCatchUp } from './catchUp.ts';
import { SlackClient } from './client.ts';
import { SlackDirectory } from './directory.ts';
import { SlackHistory } from './history.ts';
import { SlackLive } from './live.ts';
import { COOKIE, TOKEN, fakeSlack, historyOf, message, type SlackAnswer, type SlackCall } from './testing.ts';
import { SlackTranslator } from './translator.ts';

const ROSTER = [
  [{ id: 'C001', name: 'general', is_channel: true, updated: 1780000000000 }, { id: 'G001', name: 'secret', is_private: true }],
  [{ id: 'D001', is_im: true, user: 'U001' }, { id: 'G002', name: 'mpdm-me--alice-1', is_mpim: true, is_private: true }],
];
const COUNTS = {
  ok: true,
  channels: [{ id: 'C001', has_unreads: true, mention_count: 2, last_read: '1780000001.000000', latest: '1780000009.000000' }, { id: 'G001', has_unreads: false, mention_count: 0, last_read: '1780000002.000000', latest: '1780000002.000000' }],
  ims: [{ id: 'D001', has_unreads: true, mention_count: 0, last_read: '1780000003.000000', latest: '1780000010.000000' }],
  mpims: [{ id: 'G002', has_unreads: false, mention_count: 0, last_read: '0000000000.000000', latest: '1780000001.000000' }],
};
const USERS: Record<string, { id: string; name: string; profile: Record<string, string> }> = {
  U000: { id: 'U000', name: 'me', profile: { display_name: 'Me' } },
  U001: { id: 'U001', name: 'alice', profile: { real_name: 'Alice A', image_72: 'https://avatars.example/a.png' } },
};

function setup(route: (call: SlackCall) => SlackAnswer | undefined = () => undefined) {
  const server = fakeSlack((call) => {
    const own = route(call);
    if (own !== undefined) return own;
    if (call.method === 'users.conversations') {
      const page = call.args.cursor === 'next' ? 1 : 0;
      return { body: { ok: true, channels: ROSTER[page], response_metadata: { next_cursor: page === 0 ? 'next' : '' } } };
    }
    if (call.method === 'client.counts') return { body: COUNTS };
    if (call.method === 'users.info') return USERS[call.args.user!] ? { body: { ok: true, user: USERS[call.args.user!] } } : { body: { ok: false, error: 'user_not_found' } };
    if (call.method === 'conversations.history') return { body: historyOf([message(`1780000009.00000${call.args.channel === 'C001' ? 1 : 2}`, { text: `last in ${call.args.channel}` })], call.args) };
    return undefined;
  });
  const client = new SlackClient(TOKEN, COOKIE, { fetch: server.fetcher, sleep: async () => {} });
  const directory = new SlackDirectory(client, 'https://test.slack.com');
  const roomNames = new Map<string, string>();
  const history = new SlackHistory(client, directory);
  const local = memoryStore();
  const engine = new SyncEngine(local.store, new SlackTranslator(directory, 'U000', roomNames));
  const live = new SlackLive({ client, directory, history, myId: 'U000' });
  return { server, engine, history, roomNames, live, catchUp: new SlackCatchUp({ client, directory, history, roomNames, live, myId: 'U000' }), ...local };
}

test('the global pass walks the roster cursor, maps client.counts and previews the recent rooms', async () => {
  const { server, engine, catchUp, rooms, subscriptions, roomNames } = setup();
  await catchUp.global(engine, () => false);
  const roster = server.calls.filter((c) => c.method === 'users.conversations');
  assert.deepEqual(roster.map((c) => c.args.cursor), [undefined, 'next']);
  assert.deepEqual([roster[0]!.args.types, roster[0]!.args.exclude_archived, roster[0]!.args.limit], ['public_channel,private_channel,mpim,im', 'true', '200']);
  assert.deepEqual([...rooms.keys()].sort(), ['C001', 'D001', 'G001', 'G002']);
  assert.deepEqual([rooms.get('D001')?.name, rooms.get('D001')?.displayName], ['alice', 'Alice A']);
  assert.equal(rooms.get('G002')?.displayName, 'Alice A');
  assert.equal(rooms.get('C001')?.lastMessage, 'last in C001');
  assert.equal(roomNames.get('C001'), 'general');
  const c001 = subscriptions.get('C001')!;
  assert.deepEqual([c001.alert, c001.unread, c001.mentions, c001.lastSeen], [true, 2, 2, 1780000001000]);
  const d001 = subscriptions.get('D001')!;
  assert.deepEqual([d001.alert, d001.unread, d001.mentions], [true, 1, 0]);
  assert.deepEqual([subscriptions.get('G001')?.unread, subscriptions.get('G002')?.lastSeen], [0, null]);
  assert.equal(server.calls.filter((c) => c.method === 'conversations.history').length, 4);
});

test('a roster cursor seen twice fails the pass before anything is written', async () => {
  const { engine, catchUp, rooms } = setup((call) => (call.method === 'users.conversations' ? { body: { ok: true, channels: ROSTER[0], response_metadata: { next_cursor: 'again' } } } : undefined));
  await assert.rejects(catchUp.global(engine, () => false), /pagination_loop/);
  assert.equal(rooms.size, 0);
});

test('client.counts failing leaves the rooms listed without badges', async () => {
  const { engine, catchUp, rooms, subscriptions } = setup((call) => (call.method === 'client.counts' ? { body: { ok: false, error: 'unknown_method' } } : undefined));
  await catchUp.global(engine, () => false);
  assert.equal(rooms.size, 4);
  assert.ok([...subscriptions.values()].every((s) => s.unread === 0 && s.mentions === 0 && !s.alert));
});

test('client.counts failing on a later pass keeps the badges the rooms had', async () => {
  let counted = true;
  const { engine, catchUp, subscriptions, server } = setup((call) => (call.method === 'client.counts' && !counted ? { body: { ok: false, error: 'unknown_method' } } : undefined));
  await catchUp.global(engine, () => false);
  counted = false;
  subscriptions.clear();
  await catchUp.global(engine, () => false);
  assert.ok(server.calls.filter((c) => c.method === 'client.counts').length === 2);
  const c001 = subscriptions.get('C001')!;
  assert.deepEqual([c001.alert, c001.unread, c001.mentions], [true, 2, 2]);
  assert.equal(subscriptions.get('D001')?.alert, true);
});

/** A room of `n` messages one second apart, served with Slack's bounds. */
const roomOf = (n: number): Record<string, unknown>[] => Array.from({ length: n }, (_, i) => message(`${1780000000 + i}.000001`));
const served = (room: Record<string, unknown>[], over: Record<string, unknown> = {}) => (call: SlackCall) =>
  (call.method === 'conversations.history' ? { body: { ...historyOf(room, call.args), ...over } } : undefined);
const bounds = (calls: SlackCall[]) => calls.filter((c) => c.method === 'conversations.history').map((c) => [c.args.oldest, c.args.inclusive]);

test('a room catches up from its newest page, and forward from its newest exact ts only across a gap', async () => {
  const room = roomOf(2);
  const { server, engine, history, catchUp, messages } = setup(served(room));
  await history.loadHistory(engine, 'C001');
  room.push(message('1780000001.000002'), message('1780000003.000000'));
  await catchUp.room(engine, 'C001', () => false);
  assert.deepEqual(bounds(server.calls).slice(1), [[undefined, undefined]]);
  assert.equal(messages.size, 4);
  room.push(...roomOf(120).slice(4));
  await catchUp.room(engine, 'C001', () => false);
  assert.deepEqual(bounds(server.calls).slice(2), [[undefined, undefined], ['1780000003.000000', undefined]]);
  assert.equal(messages.size, room.length);
});

test('after a restart a gap is filled from the stored millisecond, inclusive', async () => {
  const room = roomOf(80);
  const { server, engine, catchUp, messages, store } = setup(served(room));
  await catchUp.room(engine, 'C001', () => false);
  assert.equal(server.calls.length, 0);
  await engine.ingestMessages([{ ...room[0]!, channel: 'C001' }]);
  assert.equal(await store.lastMessageUpdatedAt('C001'), 1780000000000);
  await catchUp.room(engine, 'C001', () => false);
  assert.deepEqual(bounds(server.calls), [[undefined, undefined], ['1780000000.000000', 'true']]);
  assert.equal(messages.size, 80);
});

test('a gap whose reading fails is read again by the next pass', async () => {
  let down = true;
  const room = roomOf(2);
  const { engine, history, catchUp, messages } = setup((call) => (down && call.args.oldest !== undefined ? { body: { ok: false, error: 'ratelimited' } } : served(room)(call)));
  await history.loadHistory(engine, 'C001');
  room.push(...roomOf(120).slice(2));
  await assert.rejects(catchUp.room(engine, 'C001', () => false), /ratelimited/);
  down = false;
  await catchUp.room(engine, 'C001', () => false);
  assert.equal(messages.size, 120);
});

test('what was deleted while away leaves with the next page, older messages and pending sends kept', async () => {
  for (const pass of ['catch-up', 'history'] as const) {
    const room = roomOf(5);
    const { engine, history, catchUp, messages, store } = setup(served(room));
    await history.loadHistory(engine, 'C001');
    await engine.ingestMessages([{ ...message('1770000000.000001'), channel: 'C001' }, { ...message('1780000002.500000'), channel: 'C002' }]);
    const sending = { ...messages.get('C001:1780000001.000001')!, id: 'local-1', updatedAt: 0 };
    await store.upsertMessage(sending);
    room.splice(1, 2);
    room[1] = { ...room[1]!, subtype: 'tombstone', thread_ts: room[1]!.ts, text: 'This message was deleted.' };
    if (pass === 'catch-up') await catchUp.room(engine, 'C001', () => false);
    else await history.loadHistory(engine, 'C001');
    assert.deepEqual([...messages.keys()].sort(), ['C001:1770000000.000001', 'C001:1780000000.000001', 'C001:1780000004.000001', 'C002:1780000002.500000', 'local-1'], pass);
  }
});

test('a page Slack cut short deletes nothing, and an older page spares what is newer than its bound', async () => {
  const whole = roomOf(5);
  const cut = setup(served([whole[0]!], { is_limited: true }));
  await cut.engine.ingestMessages(whole.map((m) => ({ ...m, channel: 'C001' })));
  await cut.history.loadHistory(cut.engine, 'C001');
  assert.equal(cut.messages.size, 5);
  const older = setup(served([whole[0]!]));
  await older.engine.ingestMessages(whole.map((m) => ({ ...m, channel: 'C001' })));
  await older.history.loadHistory(older.engine, 'C001', new Date(1780000002000).toISOString());
  assert.deepEqual([...older.messages.keys()], [whole[0]!, whole[3]!, whole[4]!].map((m) => `C001:${m.ts}`));
});

test('the muted rooms are read with the list, and kept when Slack will not tell', async () => {
  let told = true;
  const { engine, catchUp, live } = setup((call) => (call.method === 'users.prefs.get' && told ? { body: { ok: true, prefs: { muted_channels: 'C001' } } } : undefined));
  await catchUp.global(engine, () => false);
  told = false;
  await catchUp.global(engine, () => false);
  assert.deepEqual([...live.muted], ['C001']);
});

test('reconcile purges against the complete roster only', async () => {
  const { engine, catchUp, purges } = setup();
  await catchUp.reconcile(engine, () => false);
  assert.deepEqual(purges[0]?.alive, ['C001', 'G001', 'D001', 'G002']);
});

test('only an enterprise restriction switches to the boot rooms and paged recent IMs', async () => {
  const {catchUp} = setup(({method,args})=>{
    if (method==='users.conversations') return {body:{ok:false,error:'enterprise_is_restricted'}};
    if (method==='client.userBoot') return {body:{ok:true,channels:[{id:'C1'},{id:'C2',is_archived:true}],ims:[{id:'D1',user:'U1'}]}};
    if (method==='client.dms') {
      assert.equal(args.include_closed,'true');
      return {body:args.cursor ? {ok:true,ims:[{id:'D3',channel:{id:'D3',user:'U3'}}]} : {ok:true,ims:[{id:'D1',channel:{id:'D1',user:'U1'}},{id:'D2',channel:{id:'D2',user:'U2',is_open:false}}],response_metadata:{next_cursor:'next'}}};
    }
    return undefined;
  });
  assert.deepEqual((await catchUp.roster()).map(r=>[r.id,r.is_im,r.user]),[['C1',undefined,undefined],['D1',true,'U1'],['D2',true,'U2'],['D3',true,'U3']]);
});

test('a restricted roster missing its direct conversations fails instead of purging them', async () => {
  const restricted = (boot: object, dms: object) => setup(({method})=>{
    if (method==='users.conversations') return {body:{ok:false,error:'enterprise_is_restricted'}};
    if (method==='client.userBoot') return {body:{ok:true,...boot}};
    if (method==='client.dms') return {body:dms};
    return undefined;
  }).catchUp.roster();
  await assert.rejects(restricted({channels:[]},{ok:true,ims:[]}),{code:'invalid_response'});
  await assert.rejects(restricted({channels:[],ims:[]},{ok:true}),{code:'invalid_response'});
  await assert.rejects(restricted({channels:[],ims:[]},{ok:false,error:'method_deprecated'}),{code:'method_deprecated'});
});

test('a direct conversation closed in Slack is kept off the list, and stays as known when Slack does not tell', async () => {
  let ims: object[] | null = [{ id: 'D001', is_open: true }];
  const { engine, catchUp, subscriptions, rooms, live } = setup(({ method }) => {
    if (method === 'client.userBoot') return { body: ims === null ? { ok: false, error: 'fatal_error' } : { ok: true, channels: [], ims } };
    if (method === 'client.counts') return { body: { ok: true, channels: [], ims: [], mpims: [] } };
    return undefined;
  });
  const listed = async () => { await catchUp.global(engine, () => false); return subscriptions.get('D001')?.open; };
  assert.equal(await listed(), true);
  ims = [];
  assert.equal(await listed(), false);
  assert.ok(rooms.has('D001') && live.channels.has('D001'));
  ims = null;
  assert.equal(await listed(), false);
  assert.equal(subscriptions.get('G002')?.open, true);
});
