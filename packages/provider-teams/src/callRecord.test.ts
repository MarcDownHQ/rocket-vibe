import assert from 'node:assert/strict';
import { afterEach, beforeEach, mock, test } from 'node:test';

import { keepCallRecords, type MediaNews } from '@rocket-vibe/provider-api/callRecord';
import { SERVER_RING_MS, type ExternalCallEngine } from '@rocket-vibe/provider-api/calls';
import type { Session } from '@rocket-vibe/provider-api/session';
import type { Doc } from './calling.ts';
import { teamsCalls } from './calls.ts';
import type { TeamsClient } from './client.ts';
import { createTeamsProvider } from './index.ts';
import type { TeamsRooms } from './sync.ts';
import { CALL_COLLECTION, type CallPush } from './trouter.ts';

const HOST = 'https://api.flightproxy.teams.microsoft.com';
const ME = '8:orgid:00000000-0000-4000-8000-0000000000aa';
const THEM = '8:orgid:00000000-0000-4000-8000-0000000000bb';
const SESSION = {
  baseUrl: 'https://teams.microsoft.com', authToken: 'account', userId: ME, username: 'Me', kind: 'teams', siteUrl: null,
  teamsTenantId: '00000000-0000-4000-8000-000000000009', teamsRefresh: 'refresh',
} as Session;
const ROOM = '19:room@unq.gbl.spaces';
const RELAY = 'secret-bearer';
const SECRETS = ['Zed Quill', THEM, 'orgid', '15550100', '203.0.113.9', RELAY, 'hunter2hunter2hunter2hu', 'https://', ROOM];
const OFFER = 'v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\nc=IN IP4 0.0.0.0\r\n'
  + 'a=ice-pwd:hunter2hunter2hunter2hu\r\na=candidate:1 1 udp 21 203.0.113.9 50000 typ host\r\na=candidate:2 1 udp 20 203.0.113.9 50001 typ relay raddr 0.0.0.0 rport 9\r\n'
  + 'a=mid:0\r\na=sendrecv\r\na=rtpmap:111 opus/48000/2\r\n';
const ANSWER = 'v=0\r\no=- 1 0 IN IP4 127.0.0.1\r\ns=session\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\nm=audio 3480 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\na=rtpmap:111 opus/48000/2\r\na=sendrecv\r\n';

let kept: Map<string, string>;
beforeEach(() => {
  kept = new Map();
  keepCallRecords({
    names: () => [...kept.keys()], read: (name) => kept.get(name)!, remove: (name) => { kept.delete(name); },
    append: (name, text) => { kept.set(name, (kept.get(name) ?? '') + text); }, app: '1.2.3 android',
  });
  mock.timers.enable({ apis: ['Date', 'setTimeout', 'setInterval'], now: 1_700_000_000_000 });
});
afterEach(() => { keepCallRecords(null); mock.timers.reset(); });

const records = () => [...kept.values()];
/** The one call's lines, without their times and header. */
const steps = () => {
  assert.equal(kept.size, 1);
  for (const secret of SECRETS) assert.ok(!records()[0]!.includes(secret), secret);
  return records()[0]!.trimEnd().split('\n').slice(1).map((line) => line.trim());
};
const settle = async () => { for (let i = 0; i < 20; i++) await new Promise((resolve) => setImmediate(resolve)); };
const after = async (seconds: number) => { mock.timers.tick(seconds * 1000); await settle(); };

/** The account's calls against a fake calling service, on a fake engine. */
function account(refuse: (url: string, body: Doc) => Error | null = () => null) {
  let route = 'https://t/one/';
  let push: (envelope: Doc) => void = () => {};
  const ups = new Set<(on: boolean) => void>();
  const medias = new Set<(news: MediaNews) => void>();
  let leave: (reason: string) => void = () => {};
  let placed: Doc = {};
  let id = 0;
  const client = {
    relayTokens: async () => ({ tokens: [{ username: 'u', password: RELAY }] }),
    callingPoll: async () => new Promise(() => {}),
    callingPut: async () => {},
    callingPost: async (url: string, _chain: string, _message: string, body: Doc) => {
      const refused = refuse(url, body);
      if (refused !== null) throw refused;
      if (!url.endsWith('/epconv')) return {};
      placed = body;
      return { conversationController: `${HOST}/conv/1/`, links: { leave: `${HOST}/leave`, notificationLinks: `${HOST}/links` } };
    },
  } as unknown as TeamsClient;
  const rooms = { entries: new Map([[ROOM, { entry: { members: [{ mri: ME }, { mri: THEM, friendlyName: 'Zed Quill' }] } }]]) } as unknown as TeamsRooms;
  const calls = teamsCalls(client, rooms, 'tenant', ME, {
    route: () => route, pushes: (listener) => { push = listener; return () => {}; }, up: (listener) => { ups.add(listener); return () => ups.delete(listener); }, id: () => `id${++id}`, name: 'Me',
  });
  const engine: ExternalCallEngine = {
    start: async () => {}, offer: async () => OFFER, answer: async () => {}, roster: async () => {}, ended: async (reason) => { leave(reason); },
    left: () => new Promise((resolve) => { leave = resolve; }),
    media: (listener) => { medias.add(listener); return () => medias.delete(listener); },
  };
  return {
    place: () => calls.placeExternal!(ROOM, engine),
    push: async (path: string, body: Doc) => {
      const link = String(((placed.callInvitation as Doc).links as Doc).acceptance);
      const [endpoint, random] = link.split('/callAgent/')[1]!.split('/');
      push({ url: `https://t/callAgent/${endpoint}/${random}/${path}/`, body });
      await settle();
    },
    move: () => { route = 'https://t/two/'; }, up: (on: boolean) => { for (const up of ups) up(on); }, media: (news: MediaNews) => { for (const media of medias) media(news); }, hangUp: async () => { leave('client_initiated'); await settle(); },
  };
}

test('a call is told from its request to its end, and names nobody', async () => {
  const call = account();
  await call.place();
  await after(1);
  await call.push('call/progress', { callProgress: { status: 'ringing' } });
  await after(4);
  await call.push('call/acceptance', { callAcceptance: { mediaContent: { blob: ANSWER }, links: { acknowledgement: `${HOST}/ack`, callLeg: `${HOST}/leg` } } });
  call.media({ kind: 'state', state: 'connected' });
  await after(25);
  call.up(false);
  call.media({ kind: 'state', state: 'disconnected' });
  await after(2);
  call.move();
  call.up(true);
  await after(0);
  await after(4);
  call.media({ kind: 'state', state: 'connected' });
  await call.push('call/end', { callEnd: { code: 0, subCode: 5001, phrase: 'Zed Quill hung up' } });
  assert.deepEqual(steps(), [
    '0.000 address: ready',
    '0.000 rings: 1:1',
    '0.000 relays: obtained=1',
    '0.000 candidates gathered: host/udp=1, relay/udp=1',
    '0.000 candidates sent: host/udp=1, relay/udp=1',
    '0.000 call request: ok',
    '1.000 progress: ringing',
    '5.000 picked up',
    '5.000 acknowledgement: ok',
    '5.000 call leg: ok',
    '5.000 media connection: connected',
    '30.000 socket: lost',
    '30.000 media connection: disconnected',
    '32.000 socket: back',
    '32.000 address: changed',
    '32.000 call leg: ok',
    '32.000 notification links: ok',
    '36.000 media connection: connected',
    '36.000 end: by Teams, remote_ended, code=0, sub_code=5001',
  ]);
});

test('a call hung up here and one Teams refuses say so', async () => {
  const call = account();
  await call.place();
  await call.hangUp();
  assert.deepEqual(steps().slice(-2), ['0.000 call request: ok', '0.000 end: by the user, left']);

  kept.clear();
  const refused = account((url) => (url.endsWith('/epconv') ? Object.assign(new Error('4:+15550100 at https://t'), { status: 403 }) : null));
  await assert.rejects(refused.place());
  assert.deepEqual(steps().slice(-3), ['0.000 call request: status=403', '0.000 not placed: status=403', '0.000 end: by the app, connect_failed']);
});

test('a ring leaves a record, whoever ends it', async () => {
  const ring = (callId: string): CallPush => ({ kind: 'ring', callId, callerMri: THEM, callerName: 'Zed Quill', reject: null, multiParty: false, thread: null, answer: null } as unknown as CallPush);
  const ends = async (end: (provider: ReturnType<typeof createTeamsProvider>, callId: string) => unknown) => {
    kept.clear();
    const provider = createTeamsProvider(SESSION, { onTokenRejected: null }, () => 'id');
    const signal = provider.callSignal!({ collection: CALL_COLLECTION, eventKey: '', args: [ring('c1')] });
    provider.callSignal!({ collection: CALL_COLLECTION, eventKey: '', args: [ring('c1')] });
    await end(provider, (signal as { callId: string }).callId);
    return steps();
  };
  const rang = '0.000 rings: 1:1, cannot be answered here';
  assert.deepEqual(await ends((provider, id) => provider.calls!.decline!(id)), [rang, '0.000 end: by the user, declined']);
  assert.deepEqual(await ends((provider) => provider.callSignal!({ collection: CALL_COLLECTION, eventKey: '', args: [{ kind: 'moved', callId: 'c1', conversation: null }] })), [rang, '0.000 end: by Teams, stopped ringing']);
  assert.deepEqual(await ends(() => mock.timers.tick(SERVER_RING_MS)), [rang, '60.000 end: by the app, no_answer']);
});

test('the foreground provider takes the original invitation and its record with the remaining time', () => {
  const back = createTeamsProvider(SESSION, { onTokenRejected: null }, () => 'id');
  const front = createTeamsProvider(SESSION, { onTokenRejected: null }, () => 'id');
  const event = { collection: CALL_COLLECTION, eventKey: '', args: [{
    kind: 'ring', callId: 'c1', callerMri: THEM, callerName: 'Zed Quill', reject: null, multiParty: false, thread: ROOM, answer: {},
  }] };
  back.callSignal!(event);
  assert.equal(back.calls!.answerable!(ROOM), true);
  mock.timers.tick(2000);
  front.callSignal!(event);
  assert.equal(back.calls!.answerable!(ROOM), false);
  assert.equal(front.calls!.answerable!(ROOM), true);
  mock.timers.tick(57_999);
  assert.equal(front.calls!.answerable!(ROOM), true);
  mock.timers.tick(1);
  assert.equal(front.calls!.answerable!(ROOM), false);
  assert.deepEqual(steps(), ['0.000 rings: group, can be answered here', '60.000 end: by the app, no_answer']);
});
