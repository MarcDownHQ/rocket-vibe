import assert from 'node:assert/strict';
import { test } from 'node:test';
import { gzipSync } from 'node:zlib';

import { TeamsClient, callingUrl } from './client.ts';
import { callSignal, createTeamsProvider } from './index.ts';
import { routeOf } from './calls.ts';
import type { WebSocketLike } from '@rocket-vibe/provider-api/ddp';

import type { Session } from '@rocket-vibe/provider-api/session';
import type { TeamsTokens } from './auth.ts';
import { CALL_APP, CALL_COLLECTION, CHAT_APP, DECLINE_BODY, TeamsTrouter, callPush, registration } from './trouter.ts';

const base64 = (value: unknown) => Buffer.from(JSON.stringify(value)).toString('base64').replace(/=+$/, '');
const push = (body: unknown) => ({ id: 1, method: 'POST', url: '/v4/f/abc/', body: JSON.stringify(body) });

test('a ring names its caller and decline link; the conversation events after it end it', () => {
  const gp = {
    callNotification: {
      from: { id: '8:orgid:caller', displayName: 'Adà Lovelace' },
      to: { id: '8:orgid:me' },
      links: { reject: 'https://api.flightproxy.teams.microsoft.com/api/v2/ep/cc/forked/x/reject?i=1', attach: 'https://x/attach' },
    },
    conversationInvitation: { conversationController: 'https://x/conv/1', isMultiParty: false, isBroadcast: false },
    debugContent: { callId: '589ac9cc-0000-4000-8000-000000000000' },
    groupContext: null,
  };
  assert.deepEqual(callPush(push({ evt: 107, gp: base64(gp) })), {
    kind: 'ring', callId: '589ac9cc-0000-4000-8000-000000000000', callerMri: '8:orgid:caller', callerName: 'Adà Lovelace',
    reject: 'https://api.flightproxy.teams.microsoft.com/api/v2/ep/cc/forked/x/reject?i=1', multiParty: false, thread: null,
    answer: { attach: 'https://x/attach', offer: null, participant: null, conversation: 'https://x/conv/1' },
  });
  const offered = { ...gp, callNotification: { ...gp.callNotification, mediaContent: { blob: 'v=0', mediaLegId: 'LEG' } } };
  assert.deepEqual((callPush(push({ evt: 107, gp: base64(offered) })) as { answer: unknown }).answer,
    { attach: 'https://x/attach', offer: { sdp: 'v=0', sdpType: null, mediaLeg: 'LEG' }, participant: null, conversation: 'https://x/conv/1' });
  const group = { ...gp, conversationInvitation: { isMultiParty: true }, groupContext: { threadId: '19:abc@thread.v2' } };
  assert.equal((callPush(push({ evt: 107, gp: base64(group) })) as { thread: string }).thread, '19:abc@thread.v2');
  assert.deepEqual(callPush(push({ evt: 115, cp: 'gzip' })), { kind: 'moved', answeredElsewhere: true, callId: null, conversation: null });
  const cp = gzipSync(JSON.stringify({ correlationId: 'c1', conversationController: 'https://x/conv/1' })).toString('base64');
  assert.deepEqual(callPush(push({ evt: 115, cp })), { kind: 'moved', answeredElsewhere: true, callId: 'c1', conversation: null });
  assert.deepEqual(callPush(push({ evt: 116, cp })), { kind: 'moved', answeredElsewhere: false, callId: 'c1', conversation: 'https://x/conv/1' });
  assert.equal(callPush(push({ evt: 1 })), null);
  assert.equal(callPush(push({ resourceType: 'NewMessage' })), null);
  assert.equal(DECLINE_BODY.callEnd.code, 603);
});

test('a ring rings on its 1:1 or its group conversation, never my own', () => {
  const me = '8:orgid:f1c9871e-4fe6-43b1-aa6f-5151f41cb073';
  const ring = { kind: 'ring' as const, callId: 'c1', callerMri: '8:orgid:e91438dc-73eb-4dd2-9689-2d77b9bd5fcc', callerName: 'Fairouz', reject: null, multiParty: false, thread: null, answer: null };
  const oneOnOne = '19:e91438dc-73eb-4dd2-9689-2d77b9bd5fcc_f1c9871e-4fe6-43b1-aa6f-5151f41cb073@unq.gbl.spaces';
  assert.deepEqual(callSignal(ring, me), { kind: 'ring', rid: oneOnOne, messageId: 'c1', callId: oneOnOne, callerId: ring.callerMri, callerName: 'Fairouz', group: false, declineOnly: true });
  assert.deepEqual(callSignal({ ...ring, multiParty: true }, me), { kind: 'ring', rid: 'teams-ring:c1', messageId: 'c1', callId: 'teams-ring:c1', callerId: ring.callerMri, callerName: 'Fairouz', group: true, declineOnly: true });
  assert.equal(callSignal({ ...ring, multiParty: true, thread: '19:g@thread.v2' }, me)?.kind, 'ring');
  assert.equal(callSignal({ ...ring, callerMri: me }, me), null);
  assert.deepEqual(callSignal({ kind: 'moved', callId: null, conversation: null }, me), { kind: 'rung-over' });
  assert.deepEqual(callSignal({ kind: 'moved', callId: 'c1', conversation: null }, me), { kind: 'rung-over', messageId: 'c1' });
});

test('calls ring on a socket and registration of their own, beside the chat one', async () => {
  const chat = registration('a', 'https://x.trouter.teams.microsoft.com/v4/f/p/', CHAT_APP);
  const calls = registration('b', 'https://x.trouter.teams.microsoft.com/v4/f/p/', CALL_APP);
  assert.equal((chat.clientDescription as { appId: string }).appId, 'TeamsCDLWebWorker');
  assert.equal((calls.clientDescription as { appId: string }).appId, 'SkypeSpacesWeb');
  const tokens = { chat: async () => ({ skype: 's', routes: { trouter: 'https://go.trouter.teams.microsoft.com/', registrar: 'https://teams.microsoft.com/registrar/prod/V2/registrations' } }) } as unknown as TeamsTokens;
  let n = 0;
  const registered: { appId: string; id: string; path: string }[] = [];
  const fetcher = (async (url: string, init?: RequestInit) => {
    if (url.includes('/v4/a')) {
      n += 1;
      return new Response(JSON.stringify({ socketio: `https://s${n}.trouter.teams.microsoft.com/`, surl: `https://s${n}-f.trouter.teams.microsoft.com/v4/f/${n}/`, connectparams: {} }));
    }
    if (url.includes('socket.io/1/')) return new Response('sid1:40:40:websocket');
    const body = JSON.parse(String(init?.body)) as { clientDescription: { appId: string }; registrationId: string; transports: { TROUTER: { path: string }[] } };
    registered.push({ appId: body.clientDescription.appId, id: body.registrationId, path: body.transports.TROUTER[0]!.path });
    return new Response(null, { status: 202 });
  }) as typeof fetch;
  const sockets: { url: string; sent: string[] }[] = [];
  const createSocket = (url: string): WebSocketLike => {
    const record = { url, sent: [] as string[] };
    sockets.push(record);
    const ws: WebSocketLike = { send: (d) => { record.sent.push(d); }, close: () => {}, onopen: null, onmessage: null, onclose: null, onerror: null };
    setTimeout(() => ws.onmessage?.({ data: '1::' }));
    return ws;
  };
  const trouter = new TeamsTrouter(tokens, async () => [], { fetch: fetcher, createSocket });
  await trouter.connect();
  for (let i = 0; i < 20 && registered.length < 2; i++) await new Promise((r) => setTimeout(r, 5));
  trouter.close();
  assert.deepEqual(registered.map((r) => r.appId), ['TeamsCDLWebWorker', 'SkypeSpacesWeb']);
  assert.notEqual(registered[0]!.path, registered[1]!.path);
  assert.equal(sockets.length, 2);
  for (const [i, r] of registered.entries()) assert.ok(sockets[i]!.url.includes(`epid=${r.id}`));
  assert.ok(sockets[0]!.url.includes('TeamsCDL') && sockets[1]!.url.includes('SkypeSpaces'));
  assert.ok(sockets[0]!.sent.some((f) => f.includes('user.activity')));
  assert.ok(!sockets[1]!.sent.some((f) => f.includes('user.activity')));
});

test('a decline only goes to Teams calling hosts', () => {
  assert.ok(callingUrl('https://api.flightproxy.teams.microsoft.com/api/v2/ep/cc/forked/x/reject?i=1'));
  assert.ok(callingUrl('https://cc-euwe-01-prod-aks.cc.skype.com/cc/v1/forked/x/reject'));
  for (const bad of ['http://api.flightproxy.teams.microsoft.com/reject', 'https://teams.microsoft.com.evil.example/reject', 'https://user@api.flightproxy.teams.microsoft.com/reject']) {
    assert.ok(!callingUrl(bad), bad);
  }
});

test('a call waits for the socket to register again, then gives up', async () => {
  let route: string | null = null;
  setTimeout(() => { route = 'https://r/'; }, 300);
  assert.equal(await routeOf({ route: () => route }), 'https://r/');
  assert.equal(await routeOf({ route: () => null }, 300), null);
});

test('roomless Teams calls keep their own answer and decline links, and a late ring leaves no offer', async t => {
  const me = '8:orgid:me';
  const session = { kind: 'teams', teamsTenantId: 'tenant', teamsRefresh: 'refresh', userId: me, baseUrl: 'https://teams.microsoft.com', username: 'Me' } as Session;
  const provider = createTeamsProvider(session, { onTokenRejected: null }, () => 'id');
  const declined: string[] = [];
  t.mock.method(TeamsClient.prototype, 'declineCall', async (url: string) => { declined.push(url); });
  const evt = (body: object) => ({ collection: CALL_COLLECTION, eventKey: '', args: [callPush(push(body))] });
  const invite = (callId: string, id: string, displayName: string | null, isMultiParty: boolean) => evt({ evt: 107, gp: base64({
    debugContent: { callId },
    callNotification: { from: { id, displayName }, links: { attach: 'https://x/attach/' + callId, reject: 'https://x/reject/' + callId } },
    conversationInvitation: { isMultiParty, conversationController: 'https://x/conv/' + callId },
  }) });
  provider.callSignal!(evt({ evt: 116, cp: gzipSync(JSON.stringify({ correlationId: 'late' })).toString('base64') }));
  assert.equal(provider.callSignal!(invite('late', '4:+15550100', null, false)), null);
  assert.equal(provider.calls!.answerable!('teams-ring:late'), false);
  for (const [id, caller, name, group, shown] of [
    ['phone', '4:+15550100', 'Front desk', false, 'Front desk (+15550100)'],
    ['personal', '8:live:.cid.0a1b', null, false, null],
    ['group', '8:orgid:caller', 'Ada', true, 'Ada'],
  ] as const) {
    const signal = provider.callSignal!(invite(id, caller, name, group));
    assert.ok(signal?.kind === 'ring');
    assert.equal(signal.messageId, id);
    assert.equal(signal.rid, 'teams-ring:' + id);
    await assert.rejects(provider.calls!.join(signal.callId, {}, () => true), /call_not_answerable/);
    assert.equal(signal.callerName, shown);
    assert.equal(signal.group, group);
    assert.equal(signal.declineOnly, false);
    assert.equal(provider.calls!.answerable!(signal.rid), true);
    await provider.calls!.decline!(signal.callId);
    assert.equal(provider.calls!.answerable!(signal.rid), false);
    assert.equal(declined.at(-1), 'https://x/reject/' + id);
  }
  assert.equal(declined.length, 3);
});

test('two invitations in one chat keep independent answers and decline links through a socket handoff', async t => {
  const me = '8:orgid:e91438dc-73eb-4dd2-9689-2d77b9bd5fcc';
  const session = { kind: 'teams', teamsTenantId: 'tenant', teamsRefresh: 'refresh', userId: me, baseUrl: 'https://teams.microsoft.com', username: 'Me' } as Session;
  const back = createTeamsProvider(session, { onTokenRejected: null }, () => 'id');
  const front = createTeamsProvider(session, { onTokenRejected: null }, () => 'id');
  const declines: string[] = [];
  t.mock.method(TeamsClient.prototype, 'declineCall', async (url: string) => { declines.push(url); });
  const invite = (callId: string) => ({ collection: CALL_COLLECTION, eventKey: '', args: [{
    kind: 'ring', callId, callerMri: '8:orgid:f1c9871e-4fe6-43b1-aa6f-5151f41cb073', callerName: 'Ada', multiParty: false,
    thread: null, reject: 'https://x/reject/' + callId, answer: { attach: 'https://x/attach/' + callId },
  }] });
  const first = invite('one');
  const original = back.callSignal!(first);
  assert.ok(original?.kind === 'ring' && original.rid.startsWith('19:'));
  const second = front.callSignal!(invite('two'), new Set([original.rid]));
  assert.ok(second?.kind === 'ring');
  assert.notEqual(second.rid, original.rid);
  assert.deepEqual(front.callSignal!(first), original);
  assert.equal(back.calls!.answerable!(original.rid), false);
  await front.calls!.decline!(second.callId);
  assert.equal(front.calls!.answerable!(original.rid), true);
  await front.calls!.decline!(original.callId);
  assert.deepEqual(declines, ['https://x/reject/two', 'https://x/reject/one']);
});
