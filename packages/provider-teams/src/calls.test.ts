import assert from 'node:assert/strict';
import { test } from 'node:test';
import { gzipSync } from 'node:zlib';

import { callingUrl } from './client.ts';
import { callSignal } from './index.ts';
import { routeOf } from './calls.ts';
import type { WebSocketLike } from '@rocket-vibe/provider-api/ddp';

import type { TeamsTokens } from './auth.ts';
import { CALL_APP, CHAT_APP, DECLINE_BODY, TeamsTrouter, callPush, registration } from './trouter.ts';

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
  assert.deepEqual(callPush(push({ evt: 115, cp: 'gzip' })), { kind: 'moved', callId: null, conversation: null });
  const cp = gzipSync(JSON.stringify({ correlationId: 'c1', conversationController: 'https://x/conv/1' })).toString('base64');
  assert.deepEqual(callPush(push({ evt: 115, cp })), { kind: 'moved', callId: 'c1', conversation: null });
  assert.deepEqual(callPush(push({ evt: 116, cp })), { kind: 'moved', callId: 'c1', conversation: 'https://x/conv/1' });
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
