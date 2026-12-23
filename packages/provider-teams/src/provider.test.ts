import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { Session } from '@rocket-vibe/provider-api/session';
import type { LocalMessage } from '@rocket-vibe/provider-api/rows';
import type { OutboxRow, OutboxStore } from '@rocket-vibe/provider-api/outbox';
import type { SyncEngine } from '@rocket-vibe/provider-api/sync';
import { TeamsTokens, type TeamsRoutes } from './auth.ts';
import { memoryStore } from '@rocket-vibe/provider-api/testing';
import { TeamsClient, tenantEmojis } from './client.ts';
import { cardSpan, composeEdit, composeMessage } from './compose.ts';
import { TeamsMessageActions, TeamsOutbox, clientMessageId } from './outbox.ts';
import { TEAMS_EVENTS, THREAD_COUNTERS, TeamsRooms, TeamsSync, TeamsThreads, TeamsTranslator } from './sync.ts';
import { groupThread, newGroupChat, outgoingPost, postDraft, postParts, TeamsDirectory, toMessage } from './translate.ts';
import { chatEvent, parseFrame, processedMessageLossFrame } from './trouter.ts';
import { TEAMS_CAPABILITIES, createTeamsProvider, teamsPinned, typingAction } from './index.ts';
import { teamsCalls } from './calls.ts';

type Doc = Record<string, unknown>;
type Call = { method: string; url: string; body: Doc | null; headers: Record<string, string> };

const ME = '8:orgid:me';
const RID = '19:c@thread.v2';
const CHAT = 'https://emea.ng.msg.teams.microsoft.com';
const ROUTES: TeamsRoutes = {
  chat: CHAT, aggregator: 'https://teams.microsoft.com/api/csa/emea', trouter: 'https://go.trouter.teams.microsoft.com',
  registrar: 'https://teams.microsoft.com/registrar/prod', ams: 'https://eu-api.asm.skype.com', middleTier: 'https://teams.microsoft.com/api/mt/emea', presence: 'https://presence.teams.microsoft.com', search: 'https://fr-prod.asyncgw.teams.microsoft.com/msgsearch',
};
const SESSION: Session = {
  baseUrl: 'https://teams.microsoft.com', authToken: 'fixture', userId: ME, username: 'Me', kind: 'teams', siteUrl: null,
  teamsTenantId: 'tenant', teamsRefresh: 'fixture-refresh',
} as Session;

/** A fetch answering from `route`, recording each call. */
function fake(route: (call: Call) => { status?: number; body?: unknown; headers?: Record<string, string> } | 'throw', clientOptions: { me?: string; isChat?: (rid: string) => boolean } = {}) {
  const calls: Call[] = [];
  const fetcher = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const call: Call = {
      method: init?.method ?? 'GET', url: String(input),
      body: typeof init?.body === 'string' && init.body.startsWith('{') ? (JSON.parse(init.body) as Doc) : null,
      headers: (init?.headers ?? {}) as Record<string, string>,
    };
    calls.push(call);
    const answer = route(call);
    if (answer === 'throw') throw new TypeError('network down');
    return new Response(answer.body === undefined ? '' : JSON.stringify(answer.body), { status: answer.status ?? 200, headers: answer.headers });
  }) as typeof fetch;
  const client = new TeamsClient(TeamsTokens.preset(SESSION, ROUTES, 'skype-fixture', 'bearer-fixture', { fetch: fetcher }), { fetch: fetcher, ...clientOptions });
  return { calls, client };
}

const message = (id: string, extra: Doc = {}): Doc => ({
  id, messagetype: 'RichText/Html', contenttype: 'text', content: '<p>hi</p>', imdisplayname: 'Ada',
  from: `${CHAT}/v1/users/ME/contacts/8:orgid:ada`, originalarrivaltime: new Date(Number(id)).toISOString(), ...extra,
});

function engine() {
  const ingested: Doc[] = [];
  const deleted: string[] = [];
  const memory = memoryStore();
  const names = new TeamsDirectory();
  const value = {
    ingestMessages: async (docs: Doc[]) => {
      ingested.push(...docs);
      for (const raw of docs) {
        const row = toMessage(String(raw.__rid), raw, names);
        if (row) await memory.store.upsertMessage(row);
      }
    },
    syncStore: { ...memory.store, deleteMessage: async (id: string) => { deleted.push(id); await memory.store.deleteMessage(id); } },
  } as unknown as SyncEngine;
  return { value, ingested, deleted, messages: memory.messages };
}

test('history pages back through the backward link, on the chat host only', async () => {
  const older = `${CHAT}/v1/users/ME/conversations/${encodeURIComponent(RID)}/messages?syncState=older`;
  const { calls, client } = fake((call) => call.url === older
    ? { body: { messages: [message('2800'), message('2700')] } }
    : { body: { messages: [message('3000'), message('2900')], _metadata: { backwardLink: older } } });
  const sync = new TeamsSync(client, new TeamsRooms());
  const store = engine();

  assert.deepEqual(await sync.loadHistory(store.value, RID), { oldest: 2900 });
  assert.deepEqual(await sync.loadHistory(store.value, RID, new Date(2900).toISOString()), { oldest: 2700, movedBack: true });
  assert.deepEqual(store.ingested.map((m) => m.id), ['3000', '2900', '2800', '2700']);
  assert.ok(store.ingested.every((m) => m.__rid === RID));
  assert.equal(calls[1].url, older);
  assert.equal(calls[0].headers.authentication, 'skypetoken=skype-fixture');
});

test('a backward link to another host is never followed', async () => {
  const { calls, client } = fake(() => ({ body: { messages: [message('3000')], _metadata: { backwardLink: 'https://evil.example/steal' } } }));
  const sync = new TeamsSync(client, new TeamsRooms());
  const store = engine();
  await sync.loadHistory(store.value, RID);
  await sync.loadHistory(store.value, RID, new Date(3000).toISOString());
  assert.ok(calls.length > 0 && calls.every((c) => c.url.startsWith(CHAT)), calls.map((c) => c.url).join('\n'));
});

function outboxStore() {
  const rows: OutboxRow[] = [];
  const failed = new Map<string, string>();
  const stored: LocalMessage[] = [];
  const store: OutboxStore = {
    enqueueMessage: async (m: LocalMessage & { text: string }) => {
      rows.push({ id: m.id, rid: m.rid, text: m.text, threadId: m.threadId, status: 'pending', attempts: 0, createdAt: m.ts });
    },
    listToSend: async () => rows.filter((r) => r.status === 'pending'),
    markFailed: async (id, error) => { failed.set(id, error); const r = rows.find((x) => x.id === id); if (r) r.status = 'failed'; },
    rearm: async (id) => { const r = rows.find((x) => x.id === id); if (r) r.status = 'pending'; },
    deleteOutbox: async (id) => { rows.splice(rows.findIndex((r) => r.id === id), 1); },
    upsertMessage: async (m) => void stored.push(m),
    deleteOptimisticMessage: async () => {},
    roomEncrypted: async () => false,
  };
  return { store, rows, failed, stored };
}

test('a sent message is delivered once Teams echoes its client id from me', async () => {
  const rowId = '0123456789abcdef01234567';
  const marker = clientMessageId(rowId);
  const { calls, client } = fake((call) => call.method === 'POST'
    ? { status: 201, body: {} }
    : { body: { messages: [message('5000', { clientmessageid: marker, from: `${CHAT}/v1/users/ME/contacts/${ME}` })] } });
  const { store, rows, failed } = outboxStore();
  const ingested: Doc[] = [];
  const outbox = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: { id: ME, username: 'Me' }, generateId: () => rowId, ingest: async (d) => { ingested.push(d); } });

  await outbox.send(RID, 'a < b');
  const post = calls.find((c) => c.method === 'POST')!;
  assert.equal(post.body?.clientmessageid, marker);
  assert.equal(post.body?.content, '<p>a &lt; b</p>');
  assert.equal(rows.length, 0);
  assert.equal(failed.size, 0);
  assert.deepEqual(ingested.map((d) => [d.id, d.__rid]), [['5000', RID]]);
});

test('a reply is posted with the quote of the message it answers', async () => {
  const rowId = '0123456789abcdef01234568';
  const marker = clientMessageId(rowId);
  const original = message('4000', { content: '<p>Je suis outré</p>', from: `${CHAT}/v1/users/ME/contacts/8:orgid:marc`, imdisplayname: 'Marc' });
  const { calls, client } = fake((call) => {
    if (call.method === 'POST') return { status: 201, body: {} };
    if (call.url.includes('/messages/4000')) return { body: original };
    return { body: { messages: [message('5001', { clientmessageid: marker, from: `${CHAT}/v1/users/ME/contacts/${ME}` })] } };
  });
  const { store } = outboxStore();
  const outbox = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: { id: ME, username: 'Me' }, generateId: () => rowId, ingest: async () => {} });
  const link = `https://teams.microsoft.com/direct/${encodeURIComponent(RID)}?msg=${encodeURIComponent(`${RID}/4000`)}`;
  await outbox.send(RID, `[ ](${link}) bien vu`);
  const post = calls.find((c) => c.method === 'POST')!;
  const content = String(post.body?.content);
  assert.match(content, /^<blockquote itemscope="" itemtype="http:\/\/schema\.skype\.com\/Reply" itemid="4000">/);
  assert.match(content, /<p itemprop="preview">Je suis outré<\/p><\/blockquote><p>bien vu<\/p>$/);
  const rows = JSON.parse(String((post.body?.properties as Doc).qtdMsgs)) as Doc[];
  assert.deepEqual(rows, [{ messageId: '4000', sender: '8:orgid:marc', time: 4000 }]);
});

test('a reply waits while the message it answers cannot be read, and goes alone once that one is gone', async () => {
  let status = 503;
  const { calls, client } = fake((call) => {
    if (call.method === 'POST') return { status: 201, body: { OriginalArrivalTime: 5002 } };
    return call.url.includes('/messages/4000') ? { status } : { body: { messages: [] } };
  });
  const { store, rows, failed } = outboxStore();
  const outbox = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: { id: ME, username: 'Me' }, generateId: () => '0123456789abcdef01234569', ingest: async () => {} });
  await outbox.send(RID, `[ ](https://teams.microsoft.com/direct/x?msg=${encodeURIComponent(`${RID}/4000`)}) later`);
  assert.deepEqual([rows.length, failed.size, calls.some((c) => c.method === 'POST')], [1, 0, false]);
  status = 404;
  await outbox.process();
  assert.equal(calls.find((c) => c.method === 'POST')!.body?.content, '<p>later</p>');
});

test('a first message from someone new files their chat at once', async () => {
  const newChat = '19:me_nina@unq.gbl.spaces';
  const { client } = fake((call) => call.url.endsWith(`/conversations/${encodeURIComponent(newChat).replace(/%3A/gi, ':').replace(/%40/g, '@')}?view=msnp24Equivalent`)
    ? { body: { id: newChat, threadProperties: { threadType: 'chat' }, lastMessage: { id: '6000', messagetype: 'RichText/Html', content: '<p>hello</p>', from: `${CHAT}/v1/users/ME/contacts/8:orgid:nina`, imdisplayname: 'Nina', composetime: '2026-11-03T10:00:00Z' } } }
    : { body: {} });
  const rooms = new TeamsRooms();
  const sync = new TeamsSync(client, rooms, new TeamsThreads(), new TeamsDirectory(), ME);
  assert.equal(rooms.entries.has(newChat), false);
  await sync.adopt(newChat, message('6000', { content: '<p>hello</p>' }));
  assert.equal(rooms.entries.has(newChat), true, 'the chat is filed without waiting for the lists');
  assert.equal(rooms.pending.has(newChat), true, 'and kept until a list has it');
  assert.ok(rooms.withLast(newChat, message('6000', { content: '<p>hello</p>' }), false));
});

test('a send whose answer keeps being lost is looked for and sent again a few times, then marked uncertain', async () => {
  const { calls, client } = fake((call) => call.method === 'POST' ? 'throw' : { body: { messages: [message('5000', { clientmessageid: 'someone-else' })] } });
  const { store, rows, failed } = outboxStore();
  const outbox = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: { id: ME, username: 'Me' }, generateId: () => 'aa', ingest: async () => {}, online: () => false });
  const posts = () => calls.filter((c) => c.method === 'POST').length;

  await outbox.send(RID, 'hello');
  assert.deepEqual([posts(), rows[0].status, failed.size], [1, 'pending', 0]);
  await outbox.process();
  const second = calls.slice(calls.findIndex((c) => c.method === 'POST') + 1);
  assert.ok(second.findIndex((c) => c.url.includes('startTime')) < second.findIndex((c) => c.method === 'POST'));
  for (let n = 0; n < 5; n++) await outbox.process();
  assert.equal(posts(), 4);
  assert.match(failed.get('aa') ?? '', /could not be confirmed/);
});

test('a message Teams accepted and does not show yet is delivered under the id it answered', async () => {
  const { calls, client } = fake((call) => call.method === 'POST' ? { status: 201, body: { OriginalArrivalTime: 5000 } } : { body: { messages: [] } });
  const { store, rows, failed, stored } = outboxStore();
  const outbox = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: { id: ME, username: 'Me' }, generateId: () => 'aa', ingest: async () => {} });

  await outbox.send(RID, 'hello');
  assert.deepEqual([rows.length, failed.size], [0, 0]);
  assert.deepEqual(stored.map((m) => [m.id, m.text, m.ts, m.sentAs]), [[`${RID}/5000`, 'hello', 5000, clientMessageId('aa')]]);
  assert.equal(calls.filter((c) => c.method === 'POST').length, 1);
});

test('the next pass looks for a lost message before sending it again', async () => {
  let shows = false;
  const { calls, client } = fake((call) => call.method === 'POST' ? 'throw'
    : { body: { messages: shows ? [message('5000', { clientmessageid: clientMessageId('aa'), from: `${CHAT}/v1/users/ME/contacts/${ME}` })] : [] } });
  const { store, rows, failed } = outboxStore();
  const ingested: Doc[] = [];
  const outbox = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: { id: ME, username: 'Me' }, generateId: () => 'aa', ingest: async (d) => { ingested.push(d); } });

  await outbox.send(RID, 'hello');
  assert.deepEqual([failed.size, rows[0].status], [0, 'pending']);
  shows = true;
  await outbox.process();
  assert.equal(calls.filter((c) => c.method === 'POST').length, 1);
  assert.deepEqual([rows.length, ingested.map((d) => d.id)], [0, ['5000']]);
});

test('mine carry the client id they were sent with, and are deleted with their copies', async () => {
  const translator = new TeamsTranslator(new TeamsDirectory(), ME);
  const own = message('5000', { __rid: RID, clientmessageid: '77', from: `${CHAT}/v1/users/ME/contacts/${ME}` });
  assert.equal(translator.toMessage(own)?.sentAs, '77');
  assert.equal(translator.toMessage(message('5001', { __rid: RID, clientmessageid: '77' }))?.sentAs, undefined);
  const { calls, client } = fake(() => ({ body: {} }));
  const actions = new TeamsMessageActions(client, async () => {}, new TeamsDirectory(), () => false, async (id) => [id, `${RID}/6000`]);
  await actions.delete(RID, `${RID}/5000`);
  assert.deepEqual(calls.map((c) => [c.method, c.url.split('/').pop()]), [['DELETE', '5000'], ['DELETE', '6000']]);
});

test('the read horizon only moves forward', async () => {
  const { calls, client } = fake(() => ({ body: {} }));
  const actions = new TeamsMessageActions(client, async () => {});
  await actions.markRead(RID, `${RID}/500`);
  await actions.markRead(RID, `${RID}/400`);
  await actions.markRead(RID, null);
  const puts = calls.filter((c) => c.method === 'PUT');
  assert.equal(puts.length, 1);
  assert.match(String(puts[0].body?.consumptionhorizon), /^500;\d+;500$/);
  assert.ok(puts[0].url.includes('name=consumptionhorizon'));
});

test('the read horizon passes the events the aggregator lists last', async () => {
  const { calls, client } = fake(() => ({ body: {} }));
  const actions = new TeamsMessageActions(client, async () => {});
  assert.equal(await actions.markRead(RID, `${RID}/500`, 700), 700);
  assert.equal(await actions.markRead(RID, null, 700), null);
  assert.equal(await actions.markRead(RID, null, 900), 900);
  const puts = calls.filter((c) => c.method === 'PUT');
  assert.deepEqual(puts.map((p) => String(p.body?.consumptionhorizon).split(';')[0]), ['700', '900']);
});

test('a reaction Teams has no key for is refused before any write', async () => {
  const { calls, client } = fake(() => ({ body: {} }));
  const actions = new TeamsMessageActions(client, async () => {});
  await assert.rejects(actions.react(RID, `${RID}/500`, ':rocket_not_a_teams_key:', true));
  assert.deepEqual(calls.filter((c) => c.method !== 'GET'), []);
});

test('a Trouter message frame carries a chat event', () => {
  const resource = { id: '6000', conversationLink: `${CHAT}/v1/users/ME/conversations/${RID}` };
  const envelope = { id: 7, url: '/v4/f/x/messaging', body: JSON.stringify({ resourceType: 'NewMessage', resource }) };
  const frame = parseFrame(`3:12+::${JSON.stringify(envelope)}`);
  assert.equal(frame.kind, 'request');
  assert.equal(frame.kind === 'request' ? frame.ack : null, '12');
  const event = frame.kind === 'request' ? chatEvent(frame.envelope) : null;
  assert.equal(event?.name, 'NewMessage');
  assert.equal(event?.resource.id, '6000');
  assert.equal(parseFrame('3:::not json').kind, 'other');
});

test('a Trouter message loss is acknowledged with its own arguments', () => {
  const event = '5:2::{"name":"trouter.message_loss","args":[{"droppedIndicators":[{"tag":"messaging","etag":"2026-11-14T09:39:38Z"}]}]}';
  const reply = processedMessageLossFrame(event);
  assert.ok(reply?.startsWith('5:::'));
  const body = JSON.parse(reply!.slice(4)) as { name: string; args: { droppedIndicators: { etag: string }[] }[] };
  assert.equal(body.name, 'trouter.processed_message_loss');
  assert.equal(body.args[0]?.droppedIndicators[0]?.etag, '2026-11-14T09:39:38Z');
  assert.equal(processedMessageLossFrame('5:3::{"name":"trouter.connected","args":[]}'), null);
  assert.equal(processedMessageLossFrame('5:3::not json'), null);
});

test('typing posts a Control/Typing to the conversation, and a clear when it stops', async () => {
  const { calls, client } = fake(() => ({ status: 201, body: {} }));
  const dir = new TeamsDirectory();
  dir.remember(ME, 'Me');
  await typingAction(client, dir, SESSION, RID, true);
  await typingAction(client, dir, SESSION, RID, false);
  const posts = calls.filter((c) => c.method === 'POST');
  assert.equal(posts.length, 2);
  assert.ok(posts[0].url.endsWith('/messages'), posts[0].url);
  assert.equal(posts[0].body?.messagetype, 'Control/Typing');
  assert.equal(posts[0].body?.content, '');
  assert.equal(posts[1].body?.messagetype, 'Control/ClearTyping');
});

test('the Teams provider advertises typing', () => {
  assert.equal(TEAMS_CAPABILITIES.typing, true);
});

test('a thread reply is sent to the root message target', async () => {
  const rowId = 'fedcba9876543210fedcba98';
  const marker = clientMessageId(rowId);
  const root = `${RID}/900`;
  const { calls, client } = fake((call) => call.method === 'POST'
    ? { status: 201, body: {} }
    : { body: { messages: [message('950', { clientmessageid: marker, from: `${CHAT}/v1/users/ME/contacts/${ME}` })] } });
  const { store } = outboxStore();
  const outbox = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: { id: ME, username: 'Me' }, generateId: () => rowId, ingest: async () => {} });
  await outbox.send(RID, 'in the thread', root);
  const post = calls.find((c) => c.method === 'POST')!;
  assert.ok(decodeURIComponent(post.url).includes(`${RID};messageid=900/messages`), post.url);
});

test('the Teams provider advertises threads', () => {
  assert.equal(TEAMS_CAPABILITIES.threads, true);
});

test('threads are a channel\'s: a chat answers by quote', () => {
  assert.equal(TEAMS_CAPABILITIES.threadsIn?.('19:ch@thread.tacv2'), true);
  assert.equal(TEAMS_CAPABILITIES.threadsIn?.('19:group@thread.v2'), false);
  assert.equal(TEAMS_CAPABILITIES.threadsIn?.('19:a_b@unq.gbl.spaces'), false);
});

test('a post counts the replies read with it, and a live reply moves its count', async () => {
  const CH = '19:ch@thread.tacv2';
  const reply = (id: string) => message(id, { conversationLink: `${CHAT}/v1/users/ME/conversations/${CH};messageid=1000` });
  const { client } = fake(() => ({ body: { messages: [reply('1200'), reply('1100'), message('1000')] } }));
  const threads = new TeamsThreads();
  const translator = new TeamsTranslator(new TeamsDirectory(), ME, threads);
  const stored = new Map<string, LocalMessage>();
  const counters: [string, number, number | null][] = [];
  const store = {
    ingestMessages: async (docs: Doc[]) => { for (const d of docs) { const m = translator.toMessage(d); if (m) stored.set(m.id, m); } },
    syncStore: { ...memoryStore().store, deleteMessage: async () => {}, updateThreadCounters: async (id: string, n: number, last: number | null) => { counters.push([id, n, last]); } },
  } as unknown as SyncEngine;
  await new TeamsSync(client, new TeamsRooms(), threads).loadHistory(store, CH);
  assert.deepEqual(counters, [[`${CH}/1000`, 2, 1200]]);
  assert.deepEqual([stored.get(`${CH}/1000`)?.threadCount, stored.get(`${CH}/1100`)?.threadId], [2, `${CH}/1000`]);

  const live = translator.toMessage({ ...reply('1300'), __rid: CH });
  assert.equal(live?.threadId, `${CH}/1000`);
  const moved = translator.translateEvent({ collection: TEAMS_EVENTS, eventKey: THREAD_COUNTERS, args: [{ id: `${CH}/1000` }] });
  assert.deepEqual(moved, { kind: 'change', change: { type: 'thread-counters', id: `${CH}/1000`, count: 3, last: 1300 } });
  const gone = translator.translateEvent({ collection: TEAMS_EVENTS, eventKey: 'MessageUpdate', args: [{ ...reply('1300'), properties: { deletetime: 1 } }] });
  assert.equal(gone.kind, 'change');
  assert.deepEqual(threads.counters(`${CH}/1000`), { count: 2, last: 1200 });
  assert.equal(translator.toMessage({ ...message('1000'), __rid: CH })?.threadCount, 2, 'a post read again keeps its count');
});

test('chats only the chat service lists join the snapshot, paged and named', async () => {
  const second = `${CHAT}/v1/users/ME/conversations?syncState=older`;
  const last = (id: string) => ({ id, messagetype: 'RichText/Html', content: '<p>yo</p>', from: `${CHAT}/v1/users/ME/contacts/${ME}`, imdisplayname: 'Me', composetime: new Date(Number(id)).toISOString() });
  const { calls, client } = fake((call) => {
    if (call.url.includes('/api/csa/')) return { body: { chats: [{ id: '19:known@thread.v2', title: 'Known' }], teams: [] } };
    if (call.url.includes('fetchShortProfile')) return { body: { value: [{ mri: '8:orgid:bob', displayName: 'Bob Martin' }] } };
    if (call.url === second) return { body: { conversations: [{ id: '19:me_bob@unq.gbl.spaces', lastMessage: last('900') }] } };
    return { body: { conversations: [
      { id: '19:known@thread.v2', lastMessage: last('1000') },
      { id: '19:c@thread.tacv2', lastMessage: last('1000') },
      { id: '19:g@thread.v2', threadProperties: { topic: 'Point infra' }, lastMessage: last('950') },
    ], _metadata: { backwardLink: second } } };
  });
  const directory = new TeamsDirectory();
  const rooms = new TeamsRooms();
  const ingested: Doc[] = [];
  const engine = { ingestRooms: async (docs: Doc[]) => { ingested.push(...docs); }, ingestSubscriptions: async () => {} } as unknown as SyncEngine;
  await new TeamsSync(client, rooms, new TeamsThreads(), directory, ME).catchUpGlobal(engine, () => false);
  assert.deepEqual(ingested.map((d) => d.id).sort(), ['19:g@thread.v2', '19:known@thread.v2', '19:me_bob@unq.gbl.spaces']);
  assert.equal(ingested.find((d) => d.id === '19:known@thread.v2')?.title, 'Known', 'the snapshot wins');
  assert.equal(directory.name('8:orgid:bob'), 'Bob Martin');
  assert.ok(calls.some((c) => c.url === second), 'the backward link is followed');
});

test('a snapshot chat only I wrote in names its other member', async () => {
  const { calls, client } = fake((call) => {
    if (call.url.includes('/api/csa/')) return { body: { chats: [{ id: '19:me_ann@unq.gbl.spaces', isOneOnOne: true, members: [{ mri: ME }, { mri: '8:orgid:ann' }], lastMessage: { from: `${CHAT}/v1/users/ME/contacts/${ME}`, imDisplayName: 'Me' } }], teams: [] } };
    if (call.url.includes('fetchShortProfile')) return { body: { value: [{ mri: '8:orgid:ann', displayName: 'Ann Lee' }] } };
    return { body: { conversations: [] } };
  });
  const directory = new TeamsDirectory();
  const engine = { ingestRooms: async () => {}, ingestSubscriptions: async () => {} } as unknown as SyncEngine;
  await new TeamsSync(client, new TeamsRooms(), new TeamsThreads(), directory, ME).catchUpGlobal(engine, () => false);
  assert.equal(directory.name('8:orgid:ann'), 'Ann Lee');
  assert.equal(calls.filter((c) => c.url.includes('fetchShortProfile')).length, 1);
});

test('loading a thread fetches the root and the thread-scoped conversation', async () => {
  const root = `${RID}/900`;
  const seen: string[] = [];
  const { calls, client } = fake((call) => {
    seen.push(decodeURIComponent(call.url));
    return { body: { messages: [message('901'), message('902')] } };
  });
  const ingested: Doc[] = [];
  const engine = { ingestMessages: async (docs: Doc[]) => { ingested.push(...docs); }, syncStore: { ...memoryStore().store, deleteMessage: async () => {} } } as unknown as SyncEngine;
  const sync = new TeamsSync(client, new TeamsRooms());
  await sync.loadThread(engine, root);
  assert.ok(seen.some((u) => u.includes(`${RID}/messages/900`)), 'root fetched');
  assert.ok(seen.some((u) => u.includes(`${RID};messageid=900/messages`)), seen.join('\n'));
  assert.ok(ingested.length >= 2);
});

test('a pin POSTs to the CSA aggregator under the parent team; unpin DELETEs', async () => {
  const { calls, client } = fake(() => ({ status: 201, body: {} }));
  const actions = new TeamsMessageActions(client, async () => {});
  await actions.setPinned('19:team@thread.tacv2', RID, `${RID}/500`, true);
  await actions.setPinned('19:team@thread.tacv2', RID, `${RID}/500`, false);
  const pin = calls.find((c) => c.method === 'POST' && c.url.includes('/pin'));
  const unpin = calls.find((c) => c.method === 'DELETE' && c.url.includes('/pin'));
  assert.ok(pin, 'a POST to .../pin');
  assert.ok(pin!.url.endsWith('/csa/emea/api/v1/teams/19:team@thread.tacv2/channels/19:c@thread.v2/posts/500/pin'), pin!.url);
  assert.equal((pin!.headers as Record<string, string>).authorization, 'Bearer bearer-fixture');
  assert.ok(unpin, 'a DELETE to .../pin');
});

test('a call opens the conversation in Teams: a channel through its Graph group, a chat directly', async () => {
  const channel = '19:ch@thread.tacv2';
  const { calls, client } = fake((call) => {
    if (call.url.includes('/oauth2/v2.0/token')) return { body: { access_token: 'graph-fixture', expires_in: 3600 } };
    if (call.url.endsWith('/me/joinedTeams?$select=id')) return { body: { value: [{ id: 'group-1' }] } };
    if (call.url.endsWith('/teams/group-1/channels?$select=id')) return { body: { value: [{ id: channel }] } };
    return { status: 404, body: {} };
  });
  const rooms = new TeamsRooms();
  rooms.entries.set(channel, { entry: { id: channel, displayName: 'General' }, team: { id: '19:team@thread.tacv2', name: 'Team' } });
  const teams = teamsCalls(client, rooms, 'tenant-1', '8:orgid:me');
  assert.equal(
    await teams.start(channel, null, () => true),
    'https://teams.microsoft.com/l/channel/19%3Ach%40thread.tacv2/General?groupId=group-1&tenantId=tenant-1',
  );
  const before = calls.length;
  assert.equal(await teams.join(RID, {}, () => true), 'https://teams.microsoft.com/l/chat/19%3Ac%40thread.v2/conversations?tenantId=tenant-1');
  assert.equal(calls.length, before, 'a chat link needs no call');
  assert.equal(TEAMS_CAPABILITIES.videoCall, true);
});

test('starting a call in a chat rings its people by sign-in name; a channel has its own call', async () => {
  const chat = '19:aa_me@unq.gbl.spaces';
  const { client } = fake((call) => {
    if (call.url.includes('fetchShortProfile')) {
      return { body: { value: [{ mri: '8:orgid:aa', userPrincipalName: 'ada@contoso.com' }, { mri: '8:orgid:me', userPrincipalName: 'me@contoso.com' }] } };
    }
    return { status: 404, body: {} };
  });
  const rooms = new TeamsRooms();
  rooms.entries.set(chat, { entry: { id: chat, members: [{ mri: '8:orgid:me' }, { mri: '8:orgid:aa' }, { mri: '28:bot' }] }, team: null });
  rooms.entries.set('19:ch@thread.tacv2', { entry: { id: '19:ch@thread.tacv2', displayName: 'General' }, team: { id: '19:team@thread.tacv2', name: 'Team' } });
  const teams = teamsCalls(client, rooms, 'tenant-1', '8:orgid:me');
  assert.equal(await teams.start(chat, null, () => true), 'https://teams.microsoft.com/l/call/0/0?users=ada%40contoso.com&login_hint=me%40contoso.com');
  assert.equal(await teams.available(chat), true);
  assert.equal(await teams.available('19:ch@thread.tacv2'), true);
  const link = 'https://teams.microsoft.com/l/call/0/0?users=ada%40contoso.com';
  assert.equal(await teams.join(link, {}, () => true), link, 'a started call\'s link is opened as it is');
  await assert.rejects(teams.join('https://evil.example/l/call', {}, () => true));
});

test('a channel call card joins the call itself, its starter as organizer', async () => {
  const channel = '19:ch@thread.tacv2';
  const { calls, client } = fake((call) => {
    if (call.url.includes('/conversations/') && call.url.includes('/messages/1792769688903')) {
      return { body: { id: '1792769688903', messagetype: 'Event/Call', from: 'https://x/v1/users/ME/contacts/8:orgid:oid-1' } };
    }
    return { status: 404, body: {} };
  });
  const rooms = new TeamsRooms();
  rooms.entries.set(channel, { entry: { id: channel, displayName: 'General', groupId: 'group-1' }, team: { id: '19:team@thread.tacv2', name: 'Team' } });
  const teams = teamsCalls(client, rooms, 'tenant-1', '8:orgid:me');
  assert.equal(
    await teams.join(`${channel}/1792769688903`, {}, () => true),
    'https://teams.microsoft.com/l/meetup-join/19%3ach%40thread.tacv2/1792769688903?context=%7B%22Tid%22%3A%22tenant-1%22%2C%22Oid%22%3A%22oid-1%22%7D',
  );
  const before = calls.length;
  assert.equal(
    await teams.start(channel, null, () => true),
    'https://teams.microsoft.com/l/channel/19%3Ach%40thread.tacv2/General?groupId=group-1&tenantId=tenant-1',
  );
  assert.equal(calls.length, before, 'the entry carries the group id');
});

test('a channel is renamed through the templates service with its own token', async () => {
  const { calls, client } = fake((call) => {
    if (call.url.includes('/oauth2/v2.0/token')) return { body: { access_token: 'templates-fixture', expires_in: 3600 } };
    if (call.url.includes('/fabric/')) return { body: {} };
    return { status: 404, body: {} };
  });
  await client.rename('group-1', 'oid-1', 'tenant-1', 'Ops');
  const patch = calls.find((c) => c.url.includes('/fabric/'));
  assert.ok(patch, 'a PATCH to the fabric templates route');
  assert.equal(patch!.method, 'PATCH');
  assert.ok(patch!.url.endsWith('/fabric/emea/templates/api/teams/group-1/channels/OID:oid-1@tenant-1?forceSync=false'), patch!.url);
  assert.equal((patch!.headers as Record<string, string>).authorization, 'Bearer templates-fixture');
});

test('the Teams provider lists pinned messages but has no saves', async () => {
  assert.deepEqual([TEAMS_CAPABILITIES.marks, TEAMS_CAPABILITIES.stars], [true, false]);
  const pin = '{"creatorId":"8:orgid:aaa","pinnedTime":1}';
  const { client } = fake((call) => call.url.includes('/messages?') ? { body: { messages: [
    { id: '100', messagetype: 'RichText/Html', content: 'old', from: '8:orgid:aaa', originalarrivaltime: '2026-10-23T10:00:00Z', properties: { pinned: pin } },
    { id: '200', messagetype: 'RichText/Html', content: 'not pinned', from: '8:orgid:aaa', originalarrivaltime: '2026-10-23T11:00:00Z' },
    { id: '300', messagetype: 'RichText/Html', content: 'new', from: '8:orgid:aaa', originalarrivaltime: '2026-10-23T12:00:00Z', properties: { pinned: pin } },
  ] } } : { status: 404, body: {} });
  const listed = await teamsPinned(client, new TeamsDirectory(), RID);
  assert.deepEqual(listed.map((m) => m.id), [`${RID}/300`, `${RID}/100`]);
});

test('downloadUrl resolves a SharePoint share to the pre-signed Graph download url', async () => {
  const shareUrl = 'https://contoso.sharepoint.com/sites/x/report.pdf';
  const { calls, client } = fake((call) => {
    if (call.url.includes('/oauth2/v2.0/token')) return { body: { access_token: 'graph-fixture', expires_in: 3600 } };
    if (call.url.includes('/shares/u!') && call.url.endsWith('/driveItem')) {
      return { body: { '@microsoft.graph.downloadUrl': 'https://presigned.example/download' } };
    }
    return { status: 404, body: {} };
  });
  assert.equal(await client.downloadUrl(shareUrl), 'https://presigned.example/download');
  const driveItem = calls.find((c) => c.url.includes('/shares/u!'));
  assert.ok(driveItem, 'the /shares/driveItem endpoint was called');
  assert.match(String((driveItem!.headers as Record<string, string>).authorization ?? ''), /^Bearer /);
  // An unresolvable driveItem leaves the url unchanged.
  const { client: c2 } = fake((call) =>
    call.url.includes('/oauth2/v2.0/token') ? { body: { access_token: 'g', expires_in: 3600 } } : { body: {} });
  assert.equal(await c2.downloadUrl(shareUrl), shareUrl);
});

test('a chat file goes to my OneDrive chat files folder and is shared with the chat, no mail', async () => {
  const { calls, client } = fake((call) => {
    if (call.url.includes('/oauth2/v2.0/token')) return { body: { access_token: 'graph-fixture', expires_in: 3600 } };
    if (call.url.includes('/me/drive/root:/Microsoft%20Teams%20Chat%20Files?')) return { body: { id: 'F', parentReference: { driveId: 'D' } } };
    if (call.url.includes('/drives/D/items/I?')) {
      return { body: { id: 'I', name: 'note.txt', webUrl: 'https://c-my.sharepoint.com/personal/me/Documents/Microsoft Teams Chat Files/note.txt', sharepointIds: { siteUrl: 'https://c-my.sharepoint.com/personal/me', listItemUniqueId: 'U' } } };
    }
    if (call.url.includes(`/threads/${encodeURIComponent(RID).replace(/%3A/gi, ':').replace(/%40/g, '@')}`)) return { body: { members: [{ id: ME }, { id: '8:orgid:bob' }, { id: '28:bot' }] } };
    if (call.url.endsWith('/drives/D/items/I/invite')) return { body: { value: [{ id: 'p' }] } };
    return { status: 404, body: {} };
  }, { me: ME, isChat: () => true });
  assert.ok((await client.contentUrl(RID, 'note.txt')).endsWith('/drives/D/items/F:/note.txt:/content?@microsoft.graph.conflictBehavior=rename'));
  const ref = await client.fileRef(RID, 'I');
  assert.deepEqual([ref.itemId, ref.site, ref.unique], ['I', 'https://c-my.sharepoint.com/personal/me', 'U']);
  const invite = calls.find((c) => c.url.endsWith('/invite'));
  assert.deepEqual(invite?.body, { requireSignIn: true, sendInvitation: false, roles: ['read'], recipients: [{ objectId: 'bob' }] });
});

test('a chat Teams hides is listed again once opened, and a catch-up does not hide it again', () => {
  const rooms = new TeamsRooms();
  const rid = '19:a_b@unq.gbl.spaces';
  rooms.entries.set(rid, { entry: { id: rid, hidden: true, isConversationDeleted: true, members: [] }, team: null });
  const known = rooms.reveal(rid);
  assert.equal(known?.entry.hidden, undefined);
  assert.equal(known?.entry.isConversationDeleted, undefined);
  assert.equal(rooms.revealed.has(rid), true);
  assert.equal(rooms.reveal('19:unknown'), null);
});

test('the activity feed is read from the notifications conversation, back links on the chat host only', async () => {
  const feed = `${CHAT}/v1/users/ME/conversations/48%3Anotifications/messages?pageSize=200&startTime=1&view=msnp24Equivalent`;
  const older = `${CHAT}/v1/users/ME/conversations/48%3Anotifications/messages?syncState=older`;
  const { calls, client } = fake((call) => call.url === feed
    ? { body: { messages: [{ id: '2' }], _metadata: { backwardLink: older } } }
    : call.url === older
      ? { body: { messages: [{ id: '1' }], _metadata: { backwardLink: 'https://elsewhere.example/v1/next' } } }
      : { status: 404 });
  const pages = await client.activityFeed();
  assert.deepEqual(pages.map((p) => (p.messages as Doc[])[0]?.id), ['2', '1']);
  assert.deepEqual(calls.map((c) => [c.method, c.url]), [['GET', feed], ['GET', older]]);
  assert.equal(calls[0].headers.authentication, 'skypetoken=skype-fixture');
});

test('channel posts send and edit the subject separately from the formatted body', async () => {
  const rid = '19:channel@thread.tacv2';
  const draft = postDraft(' R&D <today> ', 'https://x.org');
  const post = outgoingPost(rid, null, draft);
  assert.deepEqual(post, { title: 'R&D <today>', body: 'https://x.org' });
  assert.equal(outgoingPost(rid, 'root', draft), null);
  assert.equal(outgoingPost(RID, null, draft), null);
  assert.equal(outgoingPost(rid, null, '**bold**\n\nbody'), null);
  assert.deepEqual(postParts('**R&D <today>**\n\nhttps://x.org'), post);
  const sent = composeMessage(post!.body, new TeamsDirectory(), post!.title);
  assert.equal(sent.properties?.subject, 'R&amp;D &lt;today&gt;');
  assert.equal(sent.content, '<p><a href="https://x.org">https://x.org</a></p>');
  const { calls, client } = fake(() => ({ body: message('789', sent) }));
  const actions = new TeamsMessageActions(client, async () => {});
  await actions.edit(rid, rid + '/789', postDraft('Changed', 'updated'));
  await actions.edit(rid, rid + '/789', postDraft('', 'updated'));
  const puts = calls.filter(c => c.method === 'PUT').map(c => c.body);
  assert.equal((puts[0]?.properties as Doc).subject, 'Changed');
  assert.match(String((puts[0]?.properties as Doc).edittime), /^\d+$/);
  assert.equal(puts[0]?.content, '<p>updated</p>');
  assert.equal((puts[1]?.properties as Doc).subject, '');
  assert.match(String((puts[1]?.properties as Doc).edittime), /^\d+$/);
});

test('editing a reply preserves its native quotes and replaces the body only', async () => {
  const quote = '<blockquote itemscope="" itemtype="http://schema.skype.com/Reply" itemid="123"><p itemprop="preview">A &amp; B</p></blockquote>';
  const replies = quote + quote.replace('123', '456');
  const current = message('789', { subject: 'Title', content: replies + '<blockquote>ordinary</blockquote><p>old</p>' });
  const { calls, client } = fake(() => ({ body: current }));
  const actions = new TeamsMessageActions(client, async () => {});
  await actions.edit(RID, RID + '/789', '**Title**\n\nnew https://x.org');
  assert.equal(calls.find(c => c.method === 'PUT')?.body?.content, replies + '<p>new <a href="https://x.org">https://x.org</a></p>');
});

test('editing stops before PUT if the original or its quote cannot be read', async () => {
  for (const answer of [{ status: 404 }, { body: {} }, { body: message('789', { content: '<blockquote itemtype="http://schema.skype.com/Reply">broken' }) }]) {
    const { calls, client } = fake(() => answer);
    const actions = new TeamsMessageActions(client, async () => {});
    await assert.rejects(actions.edit(RID, RID + '/789', 'new'));
    assert.equal(calls.some(c => c.method === 'PUT'), false);
  }
});

test('a group creation can return its id in the body or only in Location without a second request', async () => {
  const members = groupThread(ME, ['8:orgid:ada', '8:orgid:uma']);
  const location = 'https://emea.ng.msg.teams.microsoft.com/v1/threads/19%3Anew%40thread.v2?view=full';
  for (const [body, expected] of [
    [undefined, '19:new@thread.v2'],
    [{}, '19:new@thread.v2'],
    [{ threadResource: { id: '19:other@thread.v2' } }, '19:other@thread.v2'],
    [{ id: '19:other@thread.v2' }, '19:other@thread.v2'],
    [{ id: 'request-id', threadId: '19:other@thread.v2' }, '19:other@thread.v2'],
  ] as const) {
    const { client, calls } = fake(({ headers }) => {
      if (headers.authentication !== 'skypetoken=skype-fixture' || headers.authorization !== 'Bearer spaces-fixture') return { status: 403 };
      if (!headers['x-ms-client-version'] || headers.accept !== 'application/json') return { status: 400 };
      return { status: 201, body, headers: { Location: location } };
    });
    client.tokens.spaces = async () => 'spaces-fixture';
    const rid = await client.createGroupChat(members);
    assert.equal(rid, expected);
    assert.equal(calls.length, 1);
    assert.equal(calls[0].method, 'POST');
    assert.equal(calls[0].url, CHAT + '/v1/threads');
    assert.deepEqual(calls[0].body, members);
  }
});

test('missing and invalid group locations never cause a duplicate POST', async () => {
  for (const location of ['', '/v1/threads/19:x@thread.v2/messages', '/v1/threads/19:x%2Fy@thread.v2',
    '/v1/threads/19:meeting_x@thread.v2', '/v1/threads/19:x@thread.tacv2']) {
    const { client, calls } = fake(() => ({ status: 201, headers: { location } }));
    await assert.rejects(client.createGroupChat({}), { code: 'group_chat_answer', status: 201 });
    assert.equal(calls.length, 1);
  }
});

test('a refused group creation does not retry or hide the status', async () => {
  const { client, calls } = fake(() => ({ status: 403 }));
  await assert.rejects(client.createGroupChat(groupThread(ME, ['8:orgid:ada', '8:orgid:uma'])), { status: 403 });
  assert.equal(calls.length, 1);
});

test('group creation renews both credentials once after a 401', async () => {
  let tokensIssued = 0;
  const attempts: string[][] = [];
  const fetcher: typeof fetch = async (input, init) => {
    const url = String(input);
    if (url.startsWith('https://login.microsoftonline.com/')) {
      assert.equal(new URLSearchParams(String(init?.body)).get('scope')?.split(' ')[0], 'https://api.spaces.skype.com/.default');
      return Response.json({ access_token: 'spaces-' + ++tokensIssued });
    }
    if (url.endsWith('/authz')) {
      return Response.json({
        tokens: { skypeToken: 'chat-' + tokensIssued },
        regionGtms: { chatServiceAfd: CHAT, chatSvcAggAfd: ROUTES.aggregator },
      });
    }
    assert.equal(url, CHAT + '/v1/threads');
    const headers = init?.headers as Record<string, string>;
    attempts.push([headers.authentication, headers.authorization]);
    return attempts.length === 1 ? new Response('', { status: 401 }) : Response.json({ threadId: '19:new@thread.v2' }, { status: 201 });
  };
  const client = new TeamsClient(new TeamsTokens(SESSION, { fetch: fetcher }), { fetch: fetcher });
  assert.equal(await client.createGroupChat(groupThread(ME, ['8:orgid:ada', '8:orgid:uma'])), '19:new@thread.v2');
  assert.deepEqual(attempts, [['skypetoken=chat-1', 'Bearer spaces-1'], ['skypetoken=chat-2', 'Bearer spaces-2']]);
});

const others = ['8:orgid:ada', '8:orgid:uma'];
const suggestion = {
  ThreadId: RID, ThreadType: 'Chat', TotalChatMembersCount: 3,
  MatchingMembers: [{ MRI: others[0] }], ChatMembers: others.map(MRI => ({ MRI })),
};

test('New chat remembers an earlier exact suggestion and checks its roster before opening', async () => {
  const reads: string[] = [];
  const fetcher: typeof fetch = async (input, init) => {
    const url = new URL(String(input));
    if (url.hostname === 'login.microsoftonline.com') return Response.json({ access_token: 'fixture' });
    if (url.pathname.endsWith('/authz')) return Response.json({
      tokens: { skypeToken: 'chat' }, regionGtms: { chatServiceAfd: CHAT, chatSvcAggAfd: ROUTES.aggregator },
    });
    if (url.hostname === 'substrate.office.com') {
      assert.equal(url.searchParams.get('scenario'), 'peoplepicker.newChat');
      assert.equal(new Headers(init?.headers).get('x-client-version'), 'T2.1');
      const { EntityRequests } = JSON.parse(String(init?.body));
      const name = EntityRequests[0].Query.QueryString;
      assert.deepEqual(EntityRequests[1], { EntityType: 'Chat', Size: 20, Query: { QueryString: name } });
      return Response.json({ Groups: [
        { Type: 'People', Suggestions: [
          { MRI: '8:orgid:' + name.toLowerCase(), DisplayName: name },
          { PeopleSubtype: 'PublicDistributionList', ExternalDirectoryObjectId: 'list' },
        ] },
        { Type: 'Chat', Suggestions: name === 'Ada' ? [
          { ...suggestion, ThreadId: '19:partial@thread.v2', TotalChatMembersCount: 20 },
          { ...suggestion, ThreadId: '19:named@thread.v2', Name: 'Project' }, suggestion,
        ] : [] },
      ] });
    }
    assert.equal(init?.method, 'GET');
    reads.push(decodeURIComponent(url.pathname));
    return Response.json({ id: RID, members: [ME, ...others].map(id => ({ id })) });
  };
  const provider = createTeamsProvider(SESSION, { onTokenRejected: null }, () => 'id', { fetch: fetcher });
  const ada = await provider.searchPeople!('Ada');
  const uma = await provider.searchPeople!('Uma');
  assert.equal(ada.length, 1);
  assert.equal(uma.length, 1);
  const selected = [uma[0], ada[0]].map(person => ({ username: person.name, uid: person.id }));
  const { rid, rawRoom } = await provider.actions.openOrCreateGroupDm!(selected);
  assert.equal(rid, RID);
  assert.equal(rawRoom.id, RID);
  assert.deepEqual(reads, ['/v1/threads/' + RID]);
});

test('a changed group roster starts a fresh chat, a failed roster lookup stops before creating', async () => {
  for (const status of [200, 403, 404]) {
    const rooms = new TeamsRooms();
    rooms.rememberGroups({ Groups: [{ Type: 'Chat', Suggestions: [suggestion] }] }, ME);
    const { client, calls } = fake(call => call.method === 'GET'
      ? { status, body: { members: [ME, ...others, '8:orgid:extra'].map(id => ({ id })) } }
      : { status: 201, body: { id: '19:new@thread.v2' } });
    if (status === 403) {
      await assert.rejects(rooms.openGroup(client, ME, others), { status });
      assert.deepEqual(calls.map(c => c.method), ['GET']);
    } else {
      assert.equal((await rooms.openGroup(client, ME, others)).rid, '19:new@thread.v2');
      assert.deepEqual(calls.map(c => c.method), ['GET', 'POST']);
    }
  }
});

test('a stale suggestion falls back to a known group with the same people', async () => {
  const rooms = new TeamsRooms();
  const known = '19:known@thread.v2';
  rooms.open(newGroupChat(known, ME, others, 1));
  rooms.rememberGroups({ Groups: [{ Type: 'Chat', Suggestions: [suggestion] }] }, ME);
  const { client, calls } = fake(call => {
    assert.equal(call.method, 'GET');
    if (decodeURIComponent(call.url).includes(RID)) return { status: 404 };
    return { body: { id: known, members: [ME, ...others].map(id => ({ id })) } };
  });
  assert.equal((await rooms.openGroup(client, ME, others)).rid, known);
  assert.equal(calls.length, 2);
});

test('missing roster data cannot confirm a match or justify a duplicate', async () => {
  const rooms = new TeamsRooms();
  rooms.rememberGroups({ Groups: [{ Type: 'Chat', Suggestions: [suggestion] }] }, ME);
  const { client, calls } = fake(() => ({ body: {} }));
  await assert.rejects(rooms.openGroup(client, ME, others), { code: 'group_chat_missing_roster' });
  assert.deepEqual(calls.map(c => c.method), ['GET']);
});

test('Everyone in a group chat is a mention of the chat itself, one span', () => {
  const sent = composeMessage('hi @Everyone, look', new TeamsDirectory(), undefined, RID);
  assert.equal(sent.content, '<p>hi <span itemtype="http://schema.skype.com/Mention" itemscope="" itemid="0">Everyone</span>, look</p>');
  assert.deepEqual(JSON.parse(String(sent.properties?.mentions)), [
    { '@type': 'http://schema.skype.com/Mention', itemid: 0, mri: RID, mentionType: 'everyone', displayName: 'Everyone' },
  ]);
  assert.equal(composeMessage('hi @Everyone', new TeamsDirectory()).content, '<p>hi @Everyone</p>');
  assert.equal(composeMessage('hi @Everyones', new TeamsDirectory(), undefined, RID).content, '<p>hi @Everyones</p>');
});

test('a sent link gets the preview Teams web writes, after the message, as its links property', async () => {
  const rowId = '0123456789abcdef01234569';
  const marker = clientMessageId(rowId);
  const info = { title: 'Example Domain', description: 'An example page.', thumbnail: `${ROUTES.ams}/urlp/v1/url/image/Thumbnail?url=x` };
  const { calls, client } = fake((call) => {
    if (call.url.includes('/urlp/v1/url/info')) return { body: info };
    if (call.method === 'POST' || call.method === 'PUT') return { status: 201, body: {} };
    return { body: { messages: [message('5002', { clientmessageid: marker, from: `${CHAT}/v1/users/ME/contacts/${ME}` })] } };
  });
  const { store } = outboxStore();
  const outbox = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: { id: ME, username: 'Me' }, generateId: () => rowId, ingest: async () => {} });
  await outbox.send(RID, 'look https://example.org/page.');
  await outbox.previewsSettled();
  const post = calls.find((c) => c.method === 'POST')!;
  assert.equal(post.body?.properties, undefined);
  const info_call = calls.find((c) => c.url.includes('/urlp/v1/url/info'))!;
  assert.equal(info_call.url, `${ROUTES.ams}/urlp/v1/url/info?url=${encodeURIComponent('https://example.org/page')}`);
  assert.equal(info_call.headers.authorization, 'skype_token skype-fixture');
  const put = calls.find((c) => c.method === 'PUT')!;
  assert.equal(put.url, `${CHAT}/v1/users/ME/conversations/${RID}/messages/5002/properties?name=links`);
  assert.deepEqual(JSON.parse(String(put.body?.links)), [{
    '@type': 'http://schema.skype.com/HyperLink', itemid: '0', url: 'https://example.org/page', previewenabled: true,
    preview: { previewurl: info.thumbnail, title: 'Example Domain', description: 'An example page.' },
  }]);
  assert.ok(calls.indexOf(put) > calls.indexOf(post));
});

test('a refused preview never touches the sent message', async () => {
  const rowId = '0123456789abcdef0123456a';
  const marker = clientMessageId(rowId);
  const { calls, client } = fake((call) => {
    if (call.url.includes('/urlp/')) return { status: 500, body: {} };
    if (call.method === 'POST') return { status: 201, body: {} };
    return { body: { messages: [message('5003', { clientmessageid: marker, from: `${CHAT}/v1/users/ME/contacts/${ME}` })] } };
  });
  const { store, rows, failed } = outboxStore();
  const outbox = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: { id: ME, username: 'Me' }, generateId: () => rowId, ingest: async () => {} });
  await outbox.send(RID, 'https://example.org/ and https://contoso.sharepoint.com/x');
  await outbox.previewsSettled();
  assert.equal(rows.length, 0);
  assert.equal(failed.size, 0);
  assert.equal(calls.some((c) => c.method === 'PUT'), false);
});

test('a YouTube link is previewed from oEmbed, with the thumbnail through Teams proxy', async () => {
  const rowId = '0123456789abcdef0123456b';
  const marker = clientMessageId(rowId);
  const { calls, client } = fake((call) => {
    if (call.url.startsWith('https://www.youtube.com/oembed')) return { body: { title: 'A test video', author_name: 'A channel' } };
    if (call.method === 'POST' || call.method === 'PUT') return { status: 201, body: {} };
    return { body: { messages: [message('5004', { clientmessageid: marker, from: `${CHAT}/v1/users/ME/contacts/${ME}` })] } };
  });
  const { store } = outboxStore();
  const outbox = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: { id: ME, username: 'Me' }, generateId: () => rowId, ingest: async () => {} });
  await outbox.send(RID, 'https://youtu.be/AbC123xyz_0');
  await outbox.previewsSettled();
  assert.equal(calls.some((c) => c.url.includes('/urlp/v1/url/info')), false);
  const put = calls.find((c) => c.method === 'PUT')!;
  assert.deepEqual(JSON.parse(String(put.body?.links)), [{
    '@type': 'http://schema.skype.com/HyperLink', itemid: '0', url: 'https://youtu.be/AbC123xyz_0', previewenabled: true,
    preview: {
      previewurl: `${ROUTES.ams}/urlp/v1/url/content?url=https%3a%2f%2fi.ytimg.com%2fvi%2fAbC123xyz_0%2fmqdefault.jpg`,
      title: 'A test video', description: 'A channel',
    },
  }]);
});

test('Teams tenant emoji keep the opaque id, resolve shortcuts and reject deleted or unsafe objects', () => {
  const entries = tenantEmojis({categories:[{emoticons:[
    {id:'rvbird;0-abc',shortcuts:[':rvparrot:']},{id:'gone;0-d',isDeleted:true},{id:'bad;../evil'}
  ]}]},'https://fr-prod.asyncgw.teams.microsoft.com');
  assert.deepEqual([...entries.keys()], ['rvbird','rvparrot']);
  assert.equal(entries.get('rvparrot')?.id,'rvbird;0-abc');
  assert.match(entries.get('rvbird')!.uri,/objects\/0-abc\/views\/imgt2_anim$/);
});

test('YouTube previews use the entitled bot and bind the Adaptive Card to the message', async () => {
  const rowId = '0123456789abcdef01234569', link = 'https://youtu.be/AbCdEf12345';
  const appId = 'com.microsoft.teamspace.tab.youtube';
  const botId = '11111111-2222-3333-4444-555555555555';
  const { calls,client } = fake(call => {
    if (call.url.endsWith('/chatentitlements')) return {body:{value:{definitions:{[appId]:{messageExtensions:[{botId}]}}}}};
    if (call.url.endsWith('/invoke')) return {body:{composeExtension:{type:'result',attachments:[{
      contentType:'application/vnd.microsoft.card.adaptive',content:{type:'AdaptiveCard',body:[{type:'TextBlock',text:'demo'}]},
    }]}}};
    if (call.method === 'POST') return {status:201,body:{}};
    return {body:{messages:[message('5002',{clientmessageid:clientMessageId(rowId),from:CHAT+'/v1/users/ME/contacts/'+ME})]}};
  });
  const { store } = outboxStore();
  const outbox = new TeamsOutbox({ store, client, directory: new TeamsDirectory(), me: {id:ME,username:'Me'}, generateId:()=>rowId, ingest:async()=>{} });
  await outbox.send(RID, link);
  await outbox.previewsSettled();
  assert.deepEqual(calls.find(c=>c.url.endsWith('/invoke'))?.body?.value,{url:link});
  const sent = calls.find(c=>c.method==='POST' && c.url.endsWith('/messages'))?.body;
  const props = sent?.properties as Doc;
  const [card] = JSON.parse(String(props.cards));
  assert.equal(card.appId,appId);
  assert.ok(String(sent?.content).includes(card.cardClientId));
  assert.equal(JSON.parse(String(props.links))[0].previewenabled,false);
  assert.equal(calls.some(c=>c.method==='PUT'),false);
});

test('edits keep file, quote, image and link metadata while removing a deleted preview',()=>{
  const text='https://youtu.be/AbCdEf12345';
  const src='https://fr-prod.asyncgw.teams.microsoft.com/v1/objects/demo/views/imgo';
  const props={files:'[{"id":"f"}]',qtdMsgs:'[{"id":"q"}]',importance:'high',links:JSON.stringify([{url:text,previewenabled:false}]),
    cards:JSON.stringify([{cardClientId:'app-preview-card-ps1234'}])};
  const raw={id:'42',properties:props,amsreferences:['demo'],messagetype:'RichText/Html',content:'<img src="'+src+'" width="9"><img src="https://elsewhere.example/x">'+cardSpan('app-preview-card-ps1234')};
  const edit=(s:string)=>composeEdit(raw,undefined,s,new TeamsDirectory());
  const updated=edit(text);
  assert.deepEqual(updated.amsreferences,['demo']);
  assert.ok(String(updated.content).endsWith(raw.content));
  for (const [k,v] of Object.entries(props)) assert.equal((updated.properties as Doc)[k],v);
  const gone=edit('removed');
  assert.ok(!String(gone.content).includes('app-preview-card'));
  const removed=gone.properties as Doc;
  assert.equal(removed.links,undefined);
  assert.equal(removed.cards,undefined);
});
