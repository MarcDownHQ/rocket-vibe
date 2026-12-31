import assert from 'node:assert/strict';
import { describe, mock, test } from 'node:test';

import type { Doc } from './calling.ts';
import { answerExternalCall, CallRefused, joinThreadCall, Microphone, placeExternalCall } from './running.ts';
import { leftHere, type ExternalCallEngine } from '@rocket-vibe/provider-api/calls';

const HOST = 'https://api.flightproxy.teams.microsoft.com';
const ME = '8:orgid:me';
const OFFER = 'v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\nc=IN IP4 0.0.0.0\r\na=mid:0\r\na=sendrecv\r\na=rtpmap:111 opus/48000/2\r\n';
const ANSWER = 'v=0\r\no=- 1 0 IN IP4 127.0.0.1\r\ns=session\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\nm=audio 3480 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\na=rtpmap:111 opus/48000/2\r\na=sendrecv\r\n';

const conversation = (name: string): Doc => ({
  conversationController: `${HOST}/${name}/conv/1/`,
  links: { leave: `${HOST}/${name}/leave`, unmute: `${HOST}/${name}/unmute`, updateEndpointState: `${HOST}/${name}/state` },
});
const refusal = (status: number) => Object.assign(new Error(`http_${status}`), { status });
const at = (doc: unknown, path: string): unknown => path.split('.').reduce<unknown>((v, key) => (v as Record<string, unknown> | undefined)?.[key], doc);

/** A call placed on a fake engine against a fake calling service. */
async function placed() {
  const posted: [string, Doc][] = [];
  const said: unknown[] = [];
  const listeners = new Set<(envelope: Doc) => void>();
  let over: (conversation: string) => void = () => {};
  let id = 0;
  let microphone = true;
  let spoken: () => void = () => {};
  let offer: (sdp: string) => void = () => {};
  const refuses = new Map<string, number>();
  await placeExternalCall({
    post: async (url, _chain, body) => {
      const path = url.replace(HOST, '');
      posted.push([path, body]);
      const refused = refuses.get(path);
      if (refused !== undefined && !(path.endsWith('/leg') && body.callAcceptanceAcknowledgement !== undefined)) throw refusal(refused);
      if (path === '/api/v2/epconv') return conversation(at(body, 'callInvitation.transferor') === null ? 'placed' : 'transferred');
      if (path === '/merged/attach') return { callInvitation: { links: { acceptance: `${HOST}/merged/accept` } }, additionalActionResponses: [{ output: conversation('merged') }] };
      if (path === '/merged/accept') return { callAcceptanceAcknowledgement: { links: { callLeg: `${HOST}/merged/leg` } } };
      return {};
    },
    poll: () => new Promise(() => {}),
    put: async () => {},
    pushes: (listener) => { listeners.add(listener); return () => listeners.delete(listener); },
    over: (listener) => { over = listener; return () => {}; },
    id: () => `id${++id}`,
    me: { mri: ME, name: 'Me' },
    surl: 'https://t/',
  }, {
    start: async () => {},
    offer: async () => OFFER,
    newOffer: async () => { said.push('new offer'); return OFFER; },
    offerRejected: async () => { said.push('rejected'); },
    offerAgain: async () => { said.push('again'); },
    offers: (listener) => { offer = listener; return () => {}; },
    answer: async () => { said.push('answered'); },
    answerOffer: async (_sdp, renewal) => { said.push(renewal?.fresh ? 'fresh answer' : 'answer'); return OFFER; },
    roster: async (members) => { said.push(members); },
    ended: async (reason) => { said.push(['ended', reason]); },
    left: () => new Promise(() => {}),
    microphone: () => microphone,
    setMicrophone: async (on) => { microphone = on; spoken(); },
    spoken: (listener) => { spoken = listener; return () => {}; },
  }, ['8:orgid:bob'], null);
  const settle = async () => { for (let i = 0; i < 10; i++) await new Promise((resolve) => setImmediate(resolve)); };
  const asked = (path: string) => posted.filter(([url]) => url === path).map(([, body]) => body);
  const push = async (from: unknown, path: string, body: Doc) => {
    const [endpoint, random] = String(from).split('/callAgent/')[1]!.split('/');
    for (const listener of listeners) listener({ url: `https://t/callAgent/${endpoint}/${random}/${path}/`, body });
    await settle();
  };
  const callback = (body: Doc) => at(body, 'callInvitation.links.acceptance');
  const first = asked('/api/v2/epconv')[0]!;
  const pickUp = (from: unknown, name: string) => push(from, 'call/acceptance', { callAcceptance: {
    mediaContent: { blob: ANSWER, contentType: 'application/sdp-ngc-0.5' }, links: { acknowledgement: `${HOST}/${name}/ack`, callLeg: `${HOST}/${name}/leg`, mediaRenegotiation: `${HOST}/${name}/offer` },
  } });
  return {
    over: async (conversation: string) => { over(conversation); await settle(); },
    asked, callback, first, link: callback(first), pickUp, push, refuses, said, settle, offers: () => offer(OFFER),
    speak: async (on: boolean) => { microphone = on; spoken(); await settle(); },
    microphone: () => microphone,
    hangUp: () => push(callback(first), 'call/end', { callEnd: {} }),
  };
}

const replacement = (attach: string): Doc => ({
  callNotification: { to: { id: ME, participantId: 'kept' }, links: { attach: `${HOST}/merged/${attach}` }, mediaContent: { blob: ANSWER, mediaLegId: 'LEG' } },
  conversationInvitation: { conversationController: `${HOST}/merged/conv/1/` },
});

describe('a Teams call that moves', () => {
  test('merged into another, it goes on in the one replacing it', async () => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    await call.push(call.link, 'call/replacement', replacement('attach'));
    assert.equal(at(call.asked('/merged/accept')[0], 'callAcceptance.acceptedBy.participantId'), 'kept');
    assert.equal(call.asked('/placed/leave').length, 1);
    assert.ok(call.said.includes('fresh answer'));
    assert.equal(call.asked('/merged/leg').length, 1);
    assert.equal(at(call.asked('/merged/state')[0], 'endpointState.state.isMuted'), false);
    await call.push(call.link, 'call/end', { callEnd: {} });
    assert.notDeepEqual(call.said.at(-1), ['ended', 'remote_ended'], "the old call's end is not the new one's");
    await call.push(at(call.asked('/merged/attach')[0], 'attach.links.end'), 'call/end', { callEnd: {} });
    assert.deepEqual(call.said.at(-1), ['ended', 'remote_ended']);
  });

  test('a merge Teams refuses leaves the running call', async () => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    call.refuses.set('/merged/refused', 404);
    await call.push(call.link, 'call/replacement', replacement('refused'));
    await call.speak(false);
    assert.equal(at(call.asked('/placed/state').at(-1), 'endpointState.state.isMuted'), true);
    assert.equal(call.asked('/placed/leave').length, 0);
    await call.hangUp();
  });

  test('taken over on another device, it closes here and goes on there', async () => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    await call.push(call.link, 'call/end', { code: 0, subCode: 5027 });
    assert.deepEqual(call.said.at(-1), ['ended', 'duplicate_identity']);
    assert.equal(call.asked('/placed/leave').length, 0, 'leaving would end it on the other device');
  });

  test('a conversation told over ends its call alone, once settled', async () => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    mock.timers.enable({ apis: ['Date'], now: Date.now() });
    try {
      await call.over(`${HOST}/placed/conv/1/`);
      mock.timers.tick(6000);
      await call.over(`${HOST}/placed/conv/2/`);
      assert.ok(!call.said.some((entry) => Array.isArray(entry) && entry[0] === 'ended'));
      await call.over('https://elsewhere/conv/1?i=1');
      assert.deepEqual(call.said.at(-1), ['ended', 'remote_ended']);
    } finally {
      mock.timers.reset();
    }
  });

  test('transferred, it is left once the new one is taken', async () => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    await call.push(call.link, 'call/transfer', { callTransfer: { target: { id: '8:orgid:carl' }, transferor: { authorization: 'granted' },
      links: { transferAcceptance: `${HOST}/placed/transfer`, transferCompletion: `${HOST}/placed/transferred` } } });
    assert.equal(call.asked('/placed/transfer').length, 1);
    const again = call.asked('/api/v2/epconv')[1]!;
    assert.deepEqual(at(again, 'participants.to.0.id'), '8:orgid:carl');
    assert.equal(call.asked('/placed/leave').length, 0, 'the old call carries on while the new one rings');
    const link = call.callback(again);
    await call.pickUp(link, 'transferred');
    assert.equal(at(call.asked('/placed/transferred')[0], 'transferCompletion.code'), 0);
    assert.equal(call.asked('/placed/leave').length, 1);
    await call.push(link, 'call/end', { callEnd: {} });
  });

  test('an endpoint the roster drops ends only when its leg is gone', async () => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    const roster = (id: string): Doc => ({ participants: { [ME]: { endpoints: { [id]: { call: {} } } } } });
    const endpoint = String(at(call.first, 'participants.from.endpointId'));
    await call.push(call.link, 'conversation/rosterUpdate', roster(endpoint));
    await call.push(call.link, 'conversation/rosterUpdate', roster('another'));
    assert.ok(!call.said.some((entry) => Array.isArray(entry) && entry[0] === 'ended'));
    call.refuses.set('/placed/leg', 404);
    await call.push(call.link, 'conversation/rosterUpdate', roster(endpoint));
    await call.push(call.link, 'conversation/rosterUpdate', roster('another'));
    assert.deepEqual(call.said.at(-1), ['ended', 'duplicate_identity']);
  });
});

describe('a Teams call ringing, muted, offering', () => {
  test('a client ready before its person picks up leaves the call ringing', async () => {
    const call = await placed();
    await call.push(call.link, 'call/mediaAnswer', { mediaAnswer: { mediaContent: { blob: ANSWER }, links: {} } });
    assert.ok(!call.said.includes('answered'));
    await call.push(call.link, 'call/acceptance', { callAcceptance: { links: { acknowledgement: `${HOST}/placed/ack` } } });
    assert.ok(call.said.includes('answered'));
    assert.equal(call.asked('/placed/ack').length, 1);
    await call.hangUp();
  });

  test('a call everyone it rang turns down stops ringing', async () => {
    const call = await placed();
    await call.push(call.link, 'conversation/addParticipantFailure', { code: 603 });
    assert.deepEqual(call.said.at(-1), ['ended', 'no_answer']);
  });

  test('a call nobody took says why', async () => {
    for (const [code, reason] of [[603, 'declined'], [486, 'busy'], [408, 'no_answer']] as const) {
      const call = await placed();
      await call.push(call.link, 'call/progress', { callProgress: { status: 'ringing' } });
      await call.push(call.link, 'call/end', { callEnd: { code, subCode: 0 } });
      assert.deepEqual(call.said.at(-1), ['ended', reason]);
      assert.equal(call.asked('/placed/leave').length, 0);
    }
  });

  test('answering a caller who just gave up starts nothing and accepts nothing', async () => {
    const posted: string[] = [];
    const never = () => Promise.reject(new Error('not for a call that is over'));
    const answering = answerExternalCall({
      post: async (url) => { posted.push(url); throw refusal(404); },
      poll: never, put: never, pushes: () => () => {}, id: () => 'id', me: { mri: ME, name: 'Me' }, surl: 'https://t/',
    }, { start: never, offer: never, answer: never, answerOffer: never, roster: never, ended: never, left: never },
    { attach: `${HOST}/gone/attach`, conversation: `${HOST}/gone/conv/1/`, participant: null, offer: { sdp: ANSWER, sdpType: null, mediaLeg: null } });
    await assert.rejects(answering, (error) => error instanceof CallRefused && error.step === 'attach' && error.status === 404);
    assert.deepEqual(posted, [`${HOST}/gone/attach`]);
  });

  test('an organizer muting this side shows, and unmuting asks', async () => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    const endpoint = String(at(call.first, 'participants.from.endpointId'));
    await call.push(call.link, 'conversation/rosterUpdate', { participants: {
      [ME]: { endpoints: { [endpoint]: { call: { mediaStreams: [{ type: 'audio', serverMuted: true }] } } } },
      '8:orgid:bob': { details: { displayName: 'Bob' }, endpoints: { b: { call: {}, endpointState: { state: { isMuted: true } } } } },
    } });
    assert.equal(call.microphone(), false);
    assert.deepEqual(call.said.at(-1), [{ id: '8:orgid:bob', name: 'Bob', muted: true }]);
    assert.equal(call.asked('/placed/unmute').length, 0);
    await call.speak(true);
    assert.deepEqual(call.asked('/placed/unmute')[0]?.mediaTypes, ['audio']);
    await call.hangUp();
  });

  test('each state of the microphone is told, then a few times again', () => {
    const microphone = new Microphone();
    assert.equal(microphone.tell(false, false), 2);
    assert.equal(microphone.tell(false, false), null);
    assert.deepEqual([microphone.tell(false, true), microphone.tell(false, true), microphone.tell(false, true)], [3, 4, null]);
    assert.equal(microphone.tell(true, true), 5);
  });

  test('an offer that crossed another goes out again, one refused does not', async () => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    mock.timers.enable({ apis: ['Date'], now: Date.now() });
    try {
      call.offers();
      await call.settle();
      await call.push(call.link, 'call/rejection', { mediaNegotiationFailure: { code: 491, subCode: 3118 } });
      assert.ok(!call.said.includes('rejected'));
      mock.timers.tick(2000);
      await new Promise((resolve) => setTimeout(resolve, 2100));
      assert.ok(call.said.includes('again'));
      call.offers();
      await call.settle();
      await call.push(call.link, 'call/rejection', { mediaNegotiationFailure: { code: 488 } });
      assert.equal(call.said.at(-1), 'rejected');
    } finally {
      mock.timers.reset();
      await call.hangUp();
    }
  });

  test('an offer this side cannot answer is refused', async () => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    await call.push(call.link, 'call/mediaRenegotiation', { mediaNegotiation: { mediaContent: { blob: 'v=0' }, links: { mediaAnswer: `${HOST}/placed/answer`, rejection: `${HOST}/placed/refuse` } } });
    assert.equal(at(call.asked('/placed/refuse')[0], 'mediaNegotiationFailure.code'), 488);
    assert.equal(call.asked('/placed/answer').length, 0);
    await call.hangUp();
  });
});

describe('a Teams call left before Teams took it', () => {
  /** A calling service whose answer to `held` waits, and an engine that tells once that this side left. */
  function leaving(held: string) {
    const posted: string[] = [];
    let release: () => void = () => {};
    let hangUp: () => void = () => {};
    let listening = false;
    let id = 0;
    const settle = async () => { for (let i = 0; i < 10; i++) await new Promise((resolve) => setImmediate(resolve)); };
    const hold = async (step: string) => { if (step === held) await new Promise<void>((resolve) => { release = resolve; }); };
    const put: string[] = [];
    const deps = {
      post: async (url: string) => {
        const path = url.replace(HOST, '');
        posted.push(path);
        await hold(path);
        if (path === '/api/v2/epconv' || path === '/placed/conv/1/') return conversation('placed');
        if (path === '/merged/attach') return { callInvitation: { links: { acceptance: `${HOST}/merged/accept` } }, additionalActionResponses: [{ output: conversation('merged') }] };
        return {};
      },
      poll: () => new Promise<Doc>(() => {}),
      put: async (url: string) => { put.push(url); },
      pushes: () => () => {},
      id: () => `id${++id}`,
      me: { mri: ME, name: 'Me' },
      surl: 'https://t/',
    };
    const engine: ExternalCallEngine = {
      start: async () => {},
      offer: async () => { await hold('offer'); return OFFER; },
      answer: async () => {},
      answerOffer: async () => { await hold('answer'); return OFFER; },
      roster: async () => {},
      ended: async () => {},
      left: () => new Promise((resolve) => { hangUp = () => { if (listening) resolve('client_initiated'); }; listening = true; }),
    };
    return { deps, engine, posted, put, hangUp: async () => { hangUp(); await settle(); }, release: async () => { release(); await settle(); }, settle };
  }
  const meeting = { thread: '19:meeting_x@thread.v2', message: '0', organizer: '8:orgid:bob', tenant: 't' };
  const refused = async (call: Promise<void>) => { await assert.rejects(call, leftHere); };

  test('while its offer is made, nothing is placed', async () => {
    const { deps, engine, posted, hangUp, settle } = leaving('offer');
    const placing = refused(placeExternalCall(deps, engine, ['8:orgid:bob'], null));
    await settle();
    await hangUp();
    await placing;
    assert.deepEqual(posted, []);
  });

  test('while Teams answers the request, it is left once and nothing else', async () => {
    const { deps, engine, posted, put, hangUp, release, settle } = leaving('/api/v2/epconv');
    const placing = refused(placeExternalCall(deps, engine, ['8:orgid:bob'], null));
    await settle();
    await hangUp();
    await release();
    await placing;
    assert.deepEqual(posted, ['/api/v2/epconv', '/placed/leave']);
    assert.deepEqual(put, []);
  });

  for (const [held, asked] of [
    ['/api/v2/epconv', ['/api/v2/epconv', '/placed/leave']],
    ['/placed/conv/1/', ['/api/v2/epconv', '/placed/conv/1/', '/placed/leave']],
  ] as const) {
    test(`joining a meeting, held at ${held}, the meeting is left`, async () => {
      const { deps, engine, posted, hangUp, release, settle } = leaving(held);
      const joining = refused(joinThreadCall(deps, engine, meeting.thread, meeting));
      await settle();
      await hangUp();
      await release();
      await joining;
      assert.deepEqual(posted, asked);
    });
  }

  test('while a ring is answered, the call is not accepted', async () => {
    const { deps, engine, posted, hangUp, settle } = leaving('answer');
    const ring = { attach: `${HOST}/merged/attach`, conversation: '', participant: 'kept', offer: { sdp: ANSWER, mediaLeg: 'LEG', sdpType: null } };
    const answering = refused(answerExternalCall(deps, engine, ring as unknown as Parameters<typeof answerExternalCall>[2]));
    await settle();
    await hangUp();
    await answering;
    assert.deepEqual(posted, ['/merged/attach', '/merged/leave']);
  });
});
