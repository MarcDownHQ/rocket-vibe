import assert from 'node:assert/strict';
import { describe, mock, test, type TestContext } from 'node:test';

import type { Doc } from './calling.ts';
import { messages } from './datachannel.ts';
import { answerExternalCall, CallRefused, joinThreadCall, Microphone, otherSide, placeExternalCall, Retry, type CallDeps } from './running.ts';
import type { MediaNews } from '@rocket-vibe/provider-api/callRecord';
import { leftHere, type ExternalCallEngine, type HoldAction, type HoldControl, type HoldState, type ScreenWish, type ShareEnd, type TransferAction, type TransferState } from '@rocket-vibe/provider-api/calls';

const HOST = 'https://api.flightproxy.teams.microsoft.com';
const ME = '8:orgid:me';
const OFFER = 'v=0\r\no=- 1 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\nc=IN IP4 0.0.0.0\r\na=mid:0\r\na=sendrecv\r\na=rtpmap:111 opus/48000/2\r\n';
const ANSWER = 'v=0\r\no=- 1 0 IN IP4 127.0.0.1\r\ns=session\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\nm=audio 3480 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\na=rtpmap:111 opus/48000/2\r\na=sendrecv\r\n';

const conversation = (name: string): Doc => ({
  conversationController: `${HOST}/${name}/conv/1/`,
  links: { notificationLinks: `${HOST}/${name}/notifications`, leave: `${HOST}/${name}/leave`, unmute: `${HOST}/${name}/unmute`, updateEndpointState: `${HOST}/${name}/state` },
});
const refusal = (status: number) => Object.assign(new Error(`http_${status}`), { status });
const at = (doc: unknown, path: string): unknown => path.split('.').reduce<unknown>((v, key) => (v as Record<string, unknown> | undefined)?.[key], doc);

/** A call placed on a fake engine against a fake calling service, or with `hosted` a channel's joined. */
async function placed(hosted = false, poll?: CallDeps['poll'], localHold?: HoldControl, other = '8:orgid:bob') {
  const leave = Promise.withResolvers<string>();
  const posted: [string, Doc][] = [];
  const said: unknown[] = [];
  const listeners = new Set<(envelope: Doc) => void>();
  let over: (conversation: string) => void = () => {};
  let id = 0;
  let microphone = true;
  let spoken: () => void = () => {};
  let offer: (sdp: string) => void = () => {};
  let sent: (now: { camera: boolean; screen: boolean }) => void = () => {};
  let route: string | null = 'https://t/';
  let media: (news: MediaNews) => void = () => {}, up: (now: boolean) => void = () => {};
  let restart: (fresh: boolean) => void = () => {};
  const share = { on: false, accepted: false, ended: [] as ShareEnd[] };
  let lastParticipant = false;
  let heldBy: string | null = null;
  const window = { members: [] as string[], screens: [] as string[] };
  /** The sources asked of the media server on the data channel. */
  const wanted: unknown[] = [];
  /** What the engine was told the media server takes of this side's screen. */
  const taken: ScreenWish[] = [];
  let data: (frame: Uint8Array) => void = () => {};
  const shares = async (on: boolean) => {
    share.on = on;
    sent({ camera: false, screen: on });
    if (!hosted) offer(OFFER);
    await settle();
  };
  const refuses = new Map<string, number>();
  const deps: CallDeps = {
    post: async (url, _chain, body) => {
      const path = url.replace(HOST, '');
      posted.push([path, body]);
      if (path === '/placed/leg' && refuses.has('the new address') && JSON.stringify(body).includes('https://t2/')) throw refusal(503);
      const refused = refuses.get(path);
      const acknowledgement = path.endsWith('/leg') && body.callAcceptanceAcknowledgement !== undefined && body.callParticipantUpdate === undefined;
      if (refused !== undefined && !acknowledgement) throw refusal(refused);
      if (path === '/api/v2/epconv') {
        const created = conversation(at(body, 'callInvitation.transferor') === null ? 'placed' : 'transferred');
        if (poll) (created.links as Doc).subscribe = HOST + '/first';
        return created;
      }
      if (path === '/merged/attach') return { callInvitation: { links: { acceptance: `${HOST}/merged/accept` } }, additionalActionResponses: [{ output: conversation('merged') }] };
      if (path === '/merged/accept') return { callAcceptanceAcknowledgement: { links: { callLeg: `${HOST}/merged/leg` } } };
      return {};
    },
    poll: poll ?? (() => new Promise(() => {})),
    put: async () => {},
    pushes: (listener) => { listeners.add(listener); return () => listeners.delete(listener); },
    over: (listener) => { over = listener; return () => {}; },
    id: () => `id${++id}`,
    me: { mri: ME, name: 'Me' },
    surl: 'https://t/',
    route: () => route,
    up: (listener) => { up = listener; return () => {}; },
    prove: () => { said.push('prove'); },
  };
  const engine: ExternalCallEngine = {
    localHold,
    start: async () => {},
    offer: async () => OFFER,
    sending: () => ({ camera: false, screen: share.on }),
    sent: (listener) => { sent = listener; return () => {}; },
    shareAccepted: (accepted) => { share.accepted = accepted; },
    shareEnded: async (why) => { share.ended.push(why); void shares(false); },
    newOffer: async () => { said.push('new offer'); return OFFER; },
    offerRejected: async () => { said.push('rejected'); },
    offerAgain: async () => { said.push('again'); },
    offers: (listener) => { offer = listener; restart = (fresh) => listener(OFFER, { restart: !fresh, fresh }); return () => {}; },
    media: (listener) => { media = listener; return () => {}; },
    sendData: async (data) => { for (const m of messages(data)) if (m.type === 'sr') wanted.push(at(m, 'controlVideoStreaming.controlInfo.sourceId')); },
    screenWanted: async (wish) => { taken.push(wish); },
    data: (listener) => { data = listener; return () => {}; },
    signalling: async (now) => { said.push(now ? 'reachable' : 'unreachable'); },
    answer: async () => { said.push('answered'); },
    answerOffer: async (_sdp, renewal) => { said.push(renewal?.fresh ? 'fresh answer' : 'answer'); return OFFER; },
    lastParticipant: (alone) => { lastParticipant = alone; },
    remoteHold: (name) => { heldBy = name; },
    roster: async (members) => { said.push(members); window.members = members.map(({ id }) => id); },
    videos: async (videos) => { window.screens = videos.filter((v) => v.screen).map((v) => v.member); },
    ended: async (reason) => { said.push(['ended', reason]); },
    left: () => leave.promise,
    microphone: () => microphone,
    setMicrophone: async (on) => { microphone = on; spoken(); },
    spoken: (listener) => { spoken = listener; return () => {}; },
  };
  const settle = async () => { for (let i = 0; i < 20; i++) await new Promise((resolve) => setImmediate(resolve)); };
  if (hosted) await joinThreadCall(deps, engine, '19:x', null);
  else await placeExternalCall(deps, engine, [other], null);
  const asked = (path: string) => posted.filter(([url]) => url === path).map(([, body]) => body);
  const push = async (from: unknown, path: string, body: Doc) => {
    const [endpoint, random] = String(from).split('/callAgent/')[1]!.split('/');
    for (const listener of listeners) listener({ url: `https://t/callAgent/${endpoint}/${random}/${path}/`, body });
    await settle();
  };
  const callback = (body: Doc) => at(body, 'callInvitation.links.acceptance');
  const first = asked('/api/v2/epconv')[0]!;
  const pickUp = (from: unknown, name: string) => push(from, 'call/acceptance', { callAcceptance: {
    callKeepAliveInterval: 2700, mediaContent: { blob: ANSWER, contentType: 'application/sdp-ngc-0.5' }, links: { acknowledgement: `${HOST}/${name}/ack`, callLeg: `${HOST}/${name}/leg`, mediaRenegotiation: `${HOST}/${name}/offer` },
  } });
  return {
    over: async (conversation: string) => { over(conversation); await settle(); },
    lastParticipant: () => lastParticipant,
    heldBy: () => heldBy,
    deps, asked, callback, first, link: callback(first), pickUp, push, refuses, said, settle, share, shares, window, offers: () => offer(OFFER),
    speak: async (on: boolean) => { microphone = on; spoken(); await settle(); },
    microphone: () => microphone,
    moves: (address: string | null) => { route = address; },
    socket: async (now: boolean) => { up(now); await settle(); },
    mediaIs: (state: string) => media({ kind: 'state', state }),
    screenIs: (pictures: number, packets: number) => media({ kind: 'screen', pictures, packets }),
    wanted,
    taken,
    hears: (frame: Uint8Array) => data(frame),
    restarts: async (fresh: boolean) => { restart(fresh); await settle(); },
    told: (path: string, address: string) => asked(path).filter((body) => JSON.stringify(body).includes(address)).length,
    leave: async () => { leave.resolve('client_initiated'); await settle(); },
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

describe('a Teams call whose address moves', () => {
  /** A call under a clock that only `pass` moves. */
  const clocked = async (t: TestContext, poll?: CallDeps['poll']) => {
    mock.timers.enable({ apis: ['setTimeout', 'setInterval', 'Date'] });
    t.after(() => mock.timers.reset());
    const call = await placed(false, poll);
    const pass = async (ms: number) => {
      for (let left = ms; left > 0; left -= 250) { mock.timers.tick(250); await call.settle(); }
    };
    return { ...call, pass };
  };

  for (const local of [false, true]) {
    test(`${local ? 'leave' : 'a remote end'} bypasses blocked signalling and cancels outstanding requests`, async t => {
      const signals = new Map<string, AbortSignal>();
      const block = (name: string, signal?: AbortSignal) => {
        assert.ok(signal);
        signals.set(name, signal);
        return new Promise<Doc>((_, reject) => signal.addEventListener('abort', () => reject(refusal(0))));
      };
      const call = await clocked(t, (_, _chain, signal) => block('poll', signal));
      await call.pickUp(call.link, 'placed');
      const post = call.deps.post;
      call.deps.post = (url, chain, body, signal) => {
        if (url.endsWith('/leg')) return block('leg', signal);
        if (url.endsWith('/offer')) return block('offer', signal);
        if (url.endsWith('/leave')) assert.ok(!signal?.aborted);
        return post(url, chain, body, signal);
      };
      call.moves('https://t2/');
      await call.pass(2250);
      call.offers();
      await call.pass(500);
      assert.deepEqual([...signals.keys()], ['poll', 'leg', 'offer']);
      assert.ok([...signals.values()].every(s => !s.aborted));
      if (local) await call.leave();
      else await call.push(call.link, 'call/end', { callEnd: { code: 0 } });
      assert.ok([...signals.values()].every(s => s.aborted));
      assert.equal(call.asked('/placed/leave').length, local ? 1 : 0);
      if (!local) assert.deepEqual(call.said.at(-1), ['ended', 'remote_ended']);
      assert.ok(!call.said.includes('rejected'));
    });
  }

  for (const misses of [2, 10]) {
    test(`the lease recovers after ${misses} failures and restarts from the first address if the next expires`, async (t) => {
      const polls: [string, number][] = [];
      const call = await clocked(t, async (url) => {
        polls.push([url.slice(HOST.length), Date.now()]);
        if (polls.length <= misses) throw refusal(503);
        if (polls.length === misses + 1) return { nextSubscribeUrl: HOST + '/next' };
        if (polls.length === misses + 2) throw refusal(410);
        return new Promise<Doc>(() => {});
      });
      await call.pickUp(call.link, 'placed');
      await call.pass(60_000);
      assert.deepEqual(polls.map(([path]) => path), [...Array<string>(misses + 1).fill('/first'), '/next', '/first']);
      const gaps = polls.slice(1).map(([, time], i) => time - polls[i]![1]);
      assert.deepEqual(gaps, [...[1000, 2000, 4000, 5000, 5000, 5000, 5000, 5000, 5000, 5000].slice(0, misses), 0, 1000]);
      assert.ok(!call.said.some(Array.isArray));
      await call.hangUp();
    });
  }

  for (const status of [404, 410]) {
    test(`a missing leg (${status}) ends a call without a push and stops renewing it`, async (t) => {
      let polls = 0;
      const call = await clocked(t, async () => { polls++; throw refusal(503); });
      await call.pickUp(call.link, 'placed');
      call.refuses.set('/placed/leg', status);
      await call.pass(60_000);
      assert.deepEqual(call.said.at(-1), ['ended', 'remote_ended']);
      const stopped = polls;
      await call.pass(70_000);
      assert.equal(polls, stopped);
      assert.equal(call.asked('/placed/leg').length, 2);
      assert.equal(call.asked('/placed/leave').length, 0);
    });
  }

  test('a reconnect checks the leg immediately, even at the same address', async (t) => {
    const call = await clocked(t);
    await call.pickUp(call.link, 'placed');
    await call.socket(false);
    call.refuses.set('/placed/leg', 410);
    await call.socket(true);
    assert.ok(call.said.some((item) => Array.isArray(item) && item[1] === 'remote_ended'));
  });

  test('a missing leg during re-registration ends the call even if notification links never answer', async (t) => {
    const call = await clocked(t);
    await call.pickUp(call.link, 'placed');
    call.refuses.set('/placed/leg', 404);
    const post = call.deps.post;
    call.deps.post = (url, chain, body) => url.endsWith('/notifications') ? new Promise(() => {}) : post(url, chain, body);
    call.moves('https://t2/');
    await call.pass(2250);
    assert.deepEqual(call.said.at(-1), ['ended', 'remote_ended']);
  });

  for (const request of ['keep-alive', 'route change', 'leg change']) {
    test(`a late refusal after a ${request} cannot end a replacement leg`, async (t) => {
      const call = await clocked(t);
      await call.pickUp(call.link, 'placed');
      const held = Promise.withResolvers<Doc>();
      const post = call.deps.post;
      const delayed = request === 'leg change' ? '/intermediate/leg' : '/placed/leg';
      let pending = false;
      call.deps.post = (url, chain, body) => {
        if (!url.endsWith(delayed)) return post(url, chain, body);
        pending = true;
        return held.promise;
      };
      if (request === 'route change') call.moves('https://t2/');
      if (request === 'leg change') await call.push(call.link, 'call/mediaAcknowledgement', { mediaAcknowledgement: {}, links: { callLeg: HOST + delayed } });
      await call.pass(request === 'keep-alive' ? 60_000 : 2250);
      assert.ok(pending);
      await call.push(call.link, 'call/mediaAcknowledgement', { mediaAcknowledgement: {}, links: { callLeg: HOST + '/next/leg' } });
      assert.equal(call.asked('/next/leg').length, 1);
      held.reject(refusal(410));
      await call.settle();
      await call.pass(60_000);
      assert.equal(call.asked('/next/leg').length, 2);
      assert.ok(!call.said.some(Array.isArray));
      await call.hangUp();
    });
  }

  test('a server error and a lost answer retry sooner, then the usual interval returns', async (t) => {
    const call = await clocked(t);
    await call.pickUp(call.link, 'placed');
    const post = call.deps.post;
    const when: number[] = [];
    call.deps.post = async (url, chain, body) => {
      if (url.endsWith('/placed/leg')) {
        when.push(Date.now());
        if (when.length === 1) throw refusal(503);
        if (when.length === 2) throw new Error('offline');
      }
      return post(url, chain, body);
    };
    await call.pass(127_000);
    assert.deepEqual(when, [60_000, 62_000, 67_000, 127_000]);
    await call.hangUp();
  });

  test('tells each side until it takes the new one, and no more', async (t) => {
    const call = await clocked(t);
    await call.pickUp(call.link, 'placed');
    call.refuses.set('the new address', 503);
    call.moves('https://t2/');
    await call.pass(2250);
    assert.deepEqual([call.told('/placed/leg', 'https://t2/'), call.told('/placed/notifications', 'https://t2/')], [1, 1]);
    call.refuses.delete('the new address');
    await call.pass(2000);
    assert.equal(call.told('/placed/leg', 'https://t2/'), 2);
    await call.pass(30_000);
    assert.equal(call.told('/placed/leg', 'https://t2/'), 2, 'told again once taken');
    await call.hangUp();
  });

  test('an address lost before it was taken is told no more', async (t) => {
    const call = await clocked(t);
    await call.pickUp(call.link, 'placed');
    call.refuses.set('the new address', 503);
    call.moves('https://t2/');
    await call.pass(2250);
    call.moves(null);
    await call.pass(10_000);
    assert.equal(call.told('/placed/leg', 'https://t2/'), 1);
    call.refuses.delete('the new address');
    call.moves('https://t3/');
    await call.pass(2500);
    assert.deepEqual([call.told('/placed/leg', 'https://t3/'), call.told('/placed/leg', 'https://t2/')], [1, 1]);
    await call.hangUp();
  });

  test('moved while it rings, the conversation is told and the call connects', async (t) => {
    const call = await clocked(t);
    call.moves('https://t2/');
    await call.pass(3000);
    assert.equal(call.told('/placed/notifications', 'https://t2/'), 1);
    await call.pickUp(call.link, 'placed');
    assert.equal(call.told('/placed/leg', 'https://t2/'), 1);
    assert.ok(call.said.includes('answered'));
    await call.hangUp();
  });

  test('an offer is answered at the new one', async (t) => {
    const call = await clocked(t);
    await call.pickUp(call.link, 'placed');
    await call.shares(true);
    call.moves('https://t2/');
    await call.pass(2500);
    await call.push(call.link, 'call/mediaAnswer', { mediaAnswer: { mediaContent: { blob: ANSWER } } });
    assert.equal(call.share.accepted, true);
    await call.pass(5000);
    assert.equal(call.asked('/placed/offer').length, 1);
    await call.hangUp();
  });
});

describe('a Teams call whose media is cut', () => {
  test('the sockets prove themselves, and the engine hears of the socket once its address is known', async () => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    call.mediaIs('connected');
    assert.ok(!call.said.includes('prove'));
    call.mediaIs('disconnected');
    assert.ok(call.said.includes('prove'));
    call.moves(null);
    await call.socket(false);
    assert.equal(call.said.at(-1), 'unreachable');
    call.moves('https://t2/');
    await call.socket(true);
    assert.equal(call.said.at(-1), 'reachable');
    await call.restarts(false);
    assert.match(JSON.stringify(call.asked('/placed/offer').at(-1)), /https:\/\/t2\//);
    await call.hangUp();
  });

  for (const fresh of [false, true]) {
    test(`a restart ${fresh ? 'on a new connection ' : ''}refused over another negotiation goes out again`, async (t) => {
      t.mock.timers.enable({ apis: ['setTimeout', 'Date'] });
      const call = await placed();
      await call.pickUp(call.link, 'placed');
      call.refuses.set('/placed/offer', 491);
      await call.restarts(fresh);
      assert.equal(call.asked('/placed/offer').length, 1);
      t.mock.timers.tick(1500);
      await call.settle();
      assert.equal(call.said.at(-1), 'again');
      assert.ok(!call.said.includes('rejected'));
      await call.hangUp();
    });
  }

  test('a restart whose request fails is handed back to the engine at once', async () => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    call.refuses.set('/placed/offer', 503);
    await call.restarts(false);
    assert.equal(call.said.at(-1), 'rejected');
    await call.hangUp();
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
    try {
      await call.shares(true);
      await call.push(call.link, 'call/rejection', { mediaNegotiationFailure: { code: 491, subCode: 3118 } });
      assert.ok(!call.said.includes('rejected'));
      await new Promise((resolve) => setTimeout(resolve, 1600));
      assert.ok(call.said.includes('again'));
      call.offers();
      await call.settle();
      await call.push(call.link, 'call/rejection', { mediaNegotiationFailure: { code: 488 } });
      assert.ok(call.said.includes('rejected'));
    } finally {
      await call.hangUp();
    }
  });

  test('an offer refused for another negotiation goes again for 90 s', () => {
    const retry = new Retry();
    let now = 1000;
    const waits: number[] = [];
    for (let wait = retry.refused(1000, now); wait !== null; wait = retry.refused(1000, now)) {
      waits.push(wait);
      now += wait;
    }
    assert.ok(waits[0]! < 1500);
    assert.deepEqual(waits.slice(1, 6), [2000, 4000, 8000, 10_000, 10_000]);
    assert.equal(Math.round(now), 91_000);
    assert.ok(retry.refused(now, now)! < 1500, 'a later press waits as long');
    assert.equal(retry.refused(now, now), 2000);
    retry.wayFree();
    assert.ok(retry.refused(now, now)! < 1500, 'soon again once the way is free');
  });

  test("the other side's videos are theirs whatever the list says", () => {
    const bob = '8:orgid:bob';
    assert.equal(otherSide([], bob), bob);
    assert.equal(otherSide(['28:recorder'], bob), bob);
    assert.equal(otherSide(['28:recorder', bob], null), bob);
    assert.equal(otherSide(['8:orgid:ada', '8:orgid:Bob'], bob), '8:orgid:Bob');
    assert.equal(otherSide(['8:orgid:ada'], bob), '8:orgid:ada');
    assert.equal(otherSide(['28:echo'], null), '28:echo');
    assert.equal(otherSide([], null), 'other');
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

const HELD = ANSWER.replace('a=sendrecv', 'a=inactive');
const SHARING = `${ANSWER}m=video 3480 UDP/TLS/RTP/SAVPF 102\r\na=label:applicationsharing-video\r\na=mid:4\r\na=rtpmap:102 H264/90000\r\na=sendonly\r\n`;

/** A media server's offer: a screen's section and the data channel its requests go on. */
const SERVER = `${ANSWER}m=video 3480 UDP/TLS/RTP/SAVPF 102\r\na=label:applicationsharing-video\r\na=mid:4\r\na=rtpmap:102 H264/90000\r\na=sendrecv\r\na=x-source-streamid:212\r\n`
  + 'm=x-data 3480 RTP/SAVP 127\r\na=mid:5\r\na=sendrecv\r\na=label:data\r\na=x-source-streamid:213\r\n';
const screen = (sourceId: number, sharing: boolean) => ({ call: { mediaStreams: [{ type: 'video', label: 'applicationsharing-video', sourceId, direction: sharing ? 'sendonly' : 'inactive' }] } });
const member = (name: string, sharing: boolean): Doc => ({ details: { displayName: name }, endpoints: { [name]: screen(9, sharing) } });
/** Whether an offer or an answer of this side's says it shares its screen. */
const saysSharing = (body: Doc | undefined) => ((at(body, 'mediaNegotiation.callModalities') ?? at(body, 'mediaAnswer.callModalities')) as string[]).includes('ScreenSharer');

test('only a hosted one-to-one reports the last person leaving, until someone returns', async () => {
  for (const meeting of [false, true]) {
    const call = await placed(meeting);
    try {
      await call.pickUp(call.link, 'placed');
      const roster = (sequenceNumber: number, participants: Doc, type = 'Delta') =>
        call.push(call.link, 'conversation/rosterUpdate', { sequenceNumber, participants, type });
      const bob = '8:orgid:bob';
      const here = { [bob]: { ...member('Bob', false), version: 3 } };
      const gone = { [bob]: { state: 'inactive' } };
      await roster(1, here);
      await roster(2, gone);
      assert.equal(call.lastParticipant(), false);
      await call.push(call.link, 'call/mediaRenegotiation', { mediaNegotiation: {
        mediaContent: { blob: SERVER, newOffer: true }, links: { mediaAnswer: `${HOST}/placed/server` },
      } });
      await roster(3, { '28:recorder': member('Recorder', false) });
      assert.equal(call.lastParticipant(), false);
      await roster(4, here);
      await roster(3, gone);
      await roster(5, { [bob]: { ...gone[bob], version: 2 } });
      await roster(6, { [bob]: { details: { displayName: 'Robert' } } });
      assert.equal(call.lastParticipant(), false);
      assert.ok(call.window.members.includes(bob));
      await roster(7, gone);
      assert.equal(call.lastParticipant(), !meeting);
      await roster(8, here);
      assert.equal(call.lastParticipant(), false);
      await roster(9, {}, 'MultiPartyEndpoint');
      assert.equal(call.lastParticipant(), !meeting);
    } finally {
      await call.leave();
    }
  }
});

describe('local hold on a running Teams call', () => {
  const hold = HOST + '/hold', resume = HOST + '/resume';
  const accepted = { holdResponse: { links: { resume } } };
  const enabled = async (options: { hosted?: boolean; other?: string; ringing?: boolean } = {}) => {
    let press: (action: HoldAction) => void = () => {};
    let state: HoldState | null = null;
    let transfer: TransferState | null = null;
    let act: (action: TransferAction) => void = () => {};
    const media: boolean[] = [];
    let gate = async (_held: boolean) => true;
    const localHold: HoldControl = {
      transfer: {
        show: now => { transfer = now; },
        listen: listener => { act = listener; return () => { act = () => {}; }; },
      },
      setHeld: held => { media.push(held); return gate(held); },
      show: now => { state = now; },
      listen: listener => { press = listener; return () => { press = () => {}; }; },
    };
    const call = await placed(options.hosted, undefined, localHold, options.other);
    const requests: string[] = [];
    const post = call.deps.post;
    let reply = async (url: string): Promise<Doc> => url === resume ? {} : accepted;
    call.deps.post = async (url, chain, body, signal) => {
      if (url !== hold && url !== resume && url !== HOST + '/moved/hold') return post(url, chain, body, signal);
      requests.push(url);
      assert.ok(at(body, url === resume ? 'resume.links.resumeCompletion' : 'hold.links.holdCompletion'));
      return reply(url);
    };
    const relink = (url: string) => call.push(call.link, 'call/mediaAcknowledgement', { mediaAcknowledgement: { links: { hold: url } } });
    await relink(hold);
    if (!options.ringing) await call.pickUp(call.link, 'placed');
    return {
      ...call, requests, media, relink,
      transfer: (): TransferState | null => transfer,
      act: (action: TransferAction) => act(action),
      offerTransfer: (path = '/transfer') => call.push(call.link, 'call/mediaAcknowledgement', {
        mediaAcknowledgement: { links: { transfer: HOST + path } },
      }),
      state: (): HoldState | null => state,
      press: (action: HoldAction) => press(action),
      gate: (check: typeof gate) => { gate = check; },
      reply: (answer: typeof reply) => { reply = answer; },
    };
  };

  describe('blind transfer', () => {
    const target = '8:orgid:cal';
    const peer = '8:orgid:bob';
    type Call = Awaited<ReturnType<typeof enabled>>;
    const send = (call: Call) => call.act({ kind: 'send', target });
    const callback = (call: Call, name: string, value: Doc, attempt = 0) => {
      const link = at(call.asked('/transfer')[attempt], 'callTransfer.links.' + name);
      return call.push(link, 'call/' + name, { [name]: value });
    };
    const acceptedByPeer = (call: Call, attempt = 0) => callback(call, 'transferAcceptance', {}, attempt);
    const complete = (call: Call, value: Doc, attempt = 0) => callback(call, 'transferCompletion', value, attempt);
    const choose = async (call: Call) => {
      await call.offerTransfer();
      assert.deepEqual(call.transfer(), { phase: 'available', peer });
      call.act({ kind: 'choose' });
      await call.settle();
      assert.deepEqual(call.transfer(), { phase: 'choosing', peer });
    };

    test('holds before allowing a choice, and cancellation keeps media stopped', async () => {
      const call = await enabled();
      try {
        assert.equal(call.transfer(), null);
        const quiet = Promise.withResolvers<boolean>();
        call.gate(() => quiet.promise);
        await call.offerTransfer();
        call.act({ kind: 'choose' });
        assert.deepEqual(call.media, [true]);
        assert.equal(call.transfer()?.phase, 'preparing');
        send(call);
        assert.equal(call.asked('/transfer').length, 0);
        call.act({ kind: 'cancel' });
        quiet.resolve(true);
        await call.settle();
        assert.equal(call.state()?.phase, 'held');
        assert.equal(call.transfer()?.phase, 'available');
        send(call);
        assert.equal(call.asked('/transfer').length, 0);
        await choose(call);
        for (const bad of [ME, peer, '28:bot', '4:+15550111', '']) call.act({ kind: 'send', target: bad });
        assert.equal(call.asked('/transfer').length, 0);
        await call.offerTransfer('/moved/transfer');
        send(call);
        assert.equal(call.asked('/moved/transfer').length, 1);
        assert.deepEqual(call.requests, [hold]);
        assert.deepEqual(call.media, [true]);
      } finally { await call.leave(); }
    });

    test('a refused hold and ineligible calls cannot transfer', async () => {
      for (const options of [{}, { hosted: true }, { ringing: true }, { other: '28:bot' }]) {
        const call = await enabled(options);
        try {
          call.reply(async () => { throw refusal(403); });
          await call.offerTransfer();
          call.act({ kind: 'choose' });
          await call.settle();
          send(call);
          assert.equal(call.transfer(), null);
          assert.equal(call.asked('/transfer').length, 0);
          if (!Object.keys(options).length) assert.equal(call.state()?.phase, 'holdFailed');
          else assert.deepEqual(call.media, []);
        } finally { await call.leave(); }
      }
    });

    test('acceptance keeps the original call held until numeric completion, then leaves once', async t => {
      t.mock.timers.enable({ apis: ['Date', 'setTimeout', 'setInterval'], now: 1000 });
      const call = await enabled();
      try {
        await choose(call);
        send(call);
        send(call);
        call.press('resume');
        await call.settle();
        assert.equal(call.asked('/transfer').length, 1);
        assert.equal(at(call.asked('/transfer')[0], 'callTransfer.target.id'), target);
        assert.deepEqual(call.transfer(), { phase: 'waiting', peer, target });
        t.mock.timers.tick(1000);
        await acceptedByPeer(call);
        call.press('resume');
        call.act({ kind: 'cancel' });
        assert.deepEqual(call.transfer(), { phase: 'calling', peer, target });
        assert.deepEqual(call.asked('/placed/leave'), []);
        t.mock.timers.tick(8000);
        await complete(call, { code: 0 });
        await call.hangUp();
        assert.deepEqual(call.transfer(), { phase: 'transferred', peer, target });
        assert.ok(call.said.some(v => Array.isArray(v) && v[0] === 'ended' && v[1] === 'transferred'));
        assert.equal(call.asked('/placed/leave').length, 1);
        assert.deepEqual(call.requests, [hold]);
        assert.deepEqual(call.media, [true]);
      } finally { await call.leave(); }
    });

    test('failures keep the original call resumable, and stale callbacks cannot finish a retry', async () => {
      const call = await enabled();
      try {
        await choose(call);
        call.refuses.set('/transfer', 403);
        send(call);
        await call.settle();
        assert.equal(call.transfer()?.phase, 'failed');
        call.refuses.clear();
        send(call);
        await complete(call, { code: 0 });
        assert.equal(call.transfer()?.phase, 'waiting');
        await acceptedByPeer(call, 1);
        await complete(call, { code: 480 }, 1);
        assert.equal(call.transfer()?.phase, 'failed');
        send(call);
        await complete(call, { code: '0' }, 2);
        assert.equal(call.transfer()?.phase, 'failed');
        assert.equal(call.state()?.phase, 'held');
        assert.deepEqual(call.media, [true]);
        assert.equal(call.asked('/placed/leave').length, 0);
        call.press('resume');
        await call.settle();
        assert.deepEqual(call.media, [true, false]);
        assert.equal(call.transfer()?.phase, 'available');
      } finally { await call.leave(); }
    });

    test('30 seconds without acceptance allows retry, 60 after acceptance leaves with an unknown outcome', async t => {
      t.mock.timers.enable({ apis: ['Date', 'setTimeout', 'setInterval'], now: 1000 });
      const call = await enabled();
      try {
        await choose(call);
        send(call);
        t.mock.timers.tick(30_000);
        assert.equal(call.transfer()?.phase, 'failed');
        assert.equal(call.asked('/placed/leave').length, 0);
        send(call);
        t.mock.timers.tick(1000);
        await acceptedByPeer(call, 1);
        t.mock.timers.tick(59_999);
        assert.equal(call.transfer()?.phase, 'calling');
        t.mock.timers.tick(1);
        await complete(call, { code: 0 }, 1);
        assert.equal(call.transfer()?.phase, 'unknown');
        assert.equal(call.asked('/placed/leave').length, 1);
        assert.deepEqual(call.media, [true]);
      } finally { await call.leave(); }
    });

    test('Leave aborts an outstanding transfer and ignores its late refusal', async t => {
      t.mock.timers.enable({ apis: ['Date', 'setTimeout', 'setInterval'], now: 1000 });
      const call = await enabled();
      try {
        await choose(call);
        const post = call.deps.post;
        const reply = Promise.withResolvers<Doc>();
        const signals: AbortSignal[] = [];
        call.deps.post = (url, chain, body, signal) => {
          if (url !== HOST + '/transfer') return post(url, chain, body, signal);
          assert.ok(signal);
          signals.push(signal);
          return reply.promise;
        };
        send(call);
        assert.equal(signals.length, 1);
        assert.equal(signals[0]?.aborted, false);
        await call.leave();
        assert.equal(signals[0]?.aborted, true);
        reply.reject(refusal(403));
        t.mock.timers.tick(90_000);
        await call.settle();
        assert.equal(call.transfer(), null);
        assert.equal(call.asked('/placed/leave').length, 1);
        assert.deepEqual(call.media, [true]);
      } finally { await call.leave(); }
    });

    test('a hang-up counts as a handoff only after acceptance, and Leave always ends our side', async () => {
      for (const ending of ['before', 'after', 'leave']) {
        const call = await enabled();
        try {
          await choose(call);
          send(call);
          if (ending !== 'before') await acceptedByPeer(call);
          if (ending === 'leave') await call.leave();
          else await call.hangUp();
          await complete(call, { code: 0 });
          assert.equal(call.transfer()?.phase, ending === 'after' ? 'transferred' : undefined);
          assert.equal(call.asked('/placed/leave').length, ending === 'before' ? 0 : 1);
          assert.deepEqual(call.media, [true]);
        } finally { await call.leave(); }
      }
    });
  });

  test('silences on the press, waits for confirmation, then queues one Resume while the call keeps moving', async t => {
    t.mock.timers.enable({ apis: ['Date', 'setTimeout', 'setInterval'], now: 1000 });
    const call = await enabled();
    try {
      const quiet = Promise.withResolvers<boolean>();
      const held = Promise.withResolvers<Doc>(), resumed = Promise.withResolvers<Doc>();
      call.gate(on => on ? quiet.promise : Promise.resolve(true));
      call.reply(url => url === resume ? resumed.promise : held.promise);
      assert.equal(call.state()?.canHold, true);
      call.press('hold');
      call.press('hold');
      assert.deepEqual(call.media, [true]);
      assert.equal(call.state()?.phase, 'holding');
      await call.relink(HOST + '/moved/hold');
      assert.equal(call.requests.length, 0);
      quiet.resolve(true);
      await call.settle();
      assert.deepEqual(call.requests, [HOST + '/moved/hold']);
      call.press('resume');
      call.press('resume');
      await call.push(call.link, 'call/mediaRenegotiation', { mediaNegotiation: {
        mediaContent: { blob: SERVER, newOffer: true }, links: { mediaAnswer: HOST + '/placed/moved' },
      } });
      assert.equal(call.asked('/placed/moved').length, 1);
      t.mock.timers.tick(61_000);
      await call.settle();
      assert.ok(call.asked('/placed/leg').length >= 2);
      assert.equal(call.state()?.phase, 'holding');
      held.resolve(accepted);
      await call.settle();
      assert.equal(call.state()?.phase, 'resuming');
      assert.deepEqual(call.requests, [HOST + '/moved/hold', resume]);
      assert.deepEqual(call.media, [true]);
      resumed.resolve({});
      await call.settle();
      assert.deepEqual(call.media, [true, false]);
      assert.equal(call.state()?.phase, 'live');
      call.press('hold');
      await call.settle();
      assert.equal(call.requests.at(-1), HOST + '/moved/hold');
      assert.equal(call.state()?.phase, 'held');
    } finally { await call.hangUp(); }
  });

  test('ends an active share first, waiting for the stop answer for at most two seconds', async t => {
    t.mock.timers.enable({ apis: ['Date', 'setTimeout', 'setInterval'] });
    for (const answered of [true, false]) {
      const call = await enabled();
      try {
        const answer = () => call.push(call.link, 'call/mediaAnswer', { mediaAnswer: { mediaContent: { blob: ANSWER } } });
        await call.shares(true);
        await answer();
        call.gate(async held => { if (held) await call.shares(false); return true; });
        call.press('hold');
        await call.settle();
        await call.settle();
        assert.equal(call.share.on, false);
        assert.equal(call.state()?.shareEnded, true);
        assert.equal(call.asked('/placed/offer').length, 2);
        t.mock.timers.tick(1999);
        await call.settle();
        assert.equal(call.requests.length, 0);
        if (answered) await answer();
        else t.mock.timers.tick(1);
        await call.settle();
        assert.deepEqual(call.requests, [hold]);
        assert.equal(call.state()?.phase, 'held');
        call.press('resume');
        await call.settle();
        assert.equal(call.share.on, false);
      } finally { await call.hangUp(); }
    }
  });

  test('a refused Hold needs an explicit return and a failed Resume keeps the original address', async () => {
    const call = await enabled();
    try {
      call.reply(async () => ({}));
      call.press('hold');
      await call.settle();
      assert.equal(call.state()?.phase, 'holdFailed');
      assert.deepEqual(call.media, [true]);
      call.press('back');
      await call.settle();
      assert.deepEqual(call.requests, [hold]);
      assert.deepEqual(call.media, [true, false]);
      call.reply(async url => { if (url === resume) throw refusal(0); return accepted; });
      call.press('hold');
      await call.settle();
      const since = call.state()?.since;
      assert.ok(since);
      await call.speak(false);
      call.press('resume');
      await call.settle();
      call.press('back');
      assert.equal(call.state()?.phase, 'resumeFailed');
      assert.equal(call.state()?.since, since);
      assert.deepEqual(call.media, [true, false, true]);
      call.reply(async () => ({}));
      call.press('resume');
      await call.settle();
      assert.deepEqual(call.requests, [hold, hold, resume, resume]);
      assert.equal(call.microphone(), false);
      assert.equal(call.state()?.phase, 'live');
    } finally { await call.hangUp(); }
  });

  test('does not expose Hold before pickup, for bots, voicemail, meetings or additional people', async () => {
    for (const options of [{ ringing: true }, { hosted: true }, { other: '28:echo' }, { other: '8:orgid:cf28171e-fcfd-47e4-a1d6-79460b0b3ca0' }, {}]) {
      const call = await enabled(options);
      try {
        if (options.ringing) {
          assert.equal(call.state(), null);
          call.press('hold');
          await call.push(call.link, 'call/progress', { callProgress: { status: 'forwarded', forwardingDestinationType: 'voicemail' } });
          await call.pickUp(call.link, 'placed');
        } else if (!options.hosted && !options.other) {
          await call.push(call.link, 'conversation/rosterUpdate', { participants: { bob: member('Bob', false), ada: member('Ada', false) } });
        }
        assert.equal(call.state(), null);
        call.press('hold');
        await call.settle();
        assert.deepEqual(call.media, []);
        assert.deepEqual(call.requests, []);
      } finally { await call.hangUp(); }
    }
  });

  test('a media failure ends the call before sending, and a late reply after hang-up cannot restore media', async () => {
    const failed = await enabled();
    failed.gate(async () => false);
    failed.press('hold');
    await failed.settle();
    assert.deepEqual(failed.requests, []);
    assert.deepEqual(failed.said.at(-1), ['ended', 'connect_failed']);
    const call = await enabled();
    const pending = Promise.withResolvers<Doc>();
    call.press('hold');
    await call.settle();
    call.reply(() => pending.promise);
    call.press('resume');
    await call.hangUp();
    pending.resolve({});
    await call.settle();
    assert.deepEqual(call.media, [true]);
    assert.equal(call.state(), null);
    assert.deepEqual(call.said.at(-1), ['ended', 'remote_ended']);
  });

  test('answers with the Hold link in the acknowledgement and ends on a gone leg', async () => {
    const posted: string[] = [];
    const media: boolean[] = [];
    let press: (action: HoldAction) => void = () => {};
    const states: (HoldState | null)[] = [];
    const ended: string[] = [];
    const never = () => new Promise<never>(() => {});
    const left = Promise.withResolvers<string>();
    const deps: CallDeps = {
      post: async url => {
        posted.push(url);
        if (url === HOST + '/attach') return {
          callInvitation: { links: { acceptance: HOST + '/accept' } },
          additionalActionResponses: [{ output: conversation('answered') }],
        };
        if (url === HOST + '/accept') return { callAcceptanceAcknowledgement: { links: { hold } } };
        if (url === hold) return accepted;
        if (url === resume) throw refusal(410);
        return {};
      },
      poll: never, put: async () => {}, pushes: () => () => {}, id: () => 'id', me: { mri: ME, name: 'Me' }, surl: 'https://t/',
    };
    const engine: ExternalCallEngine = {
      start: async () => {}, offer: never, answer: never, answerOffer: async () => OFFER,
      roster: async () => {}, ended: async reason => { ended.push(reason); }, left: () => left.promise,
      localHold: {
        listen: action => { press = action; return () => {}; },
        show: state => states.push(state),
        setHeld: async held => { media.push(held); return true; },
      },
    };
    try {
      await answerExternalCall(deps, engine, { attach: HOST + '/attach', conversation: HOST + '/conv/1/', participant: null,
        offer: { sdp: ANSWER, mediaLeg: null, sdpType: null } }, '8:orgid:bob');
      assert.ok(states.at(-1)?.canHold);
      press('hold');
      await new Promise(resolve => setImmediate(resolve));
      assert.equal(states.at(-1)?.phase, 'held');
      press('resume');
      await new Promise(resolve => setImmediate(resolve));
      assert.deepEqual(ended, ['remote_ended']);
      assert.deepEqual(media, [true]);
      assert.equal(states.at(-1), null);
      assert.ok(!posted.includes(HOST + '/answered/leave'));
    } finally { left.resolve('client_initiated'); }
  });

  test('a stalled media stop fails closed, including a late confirmation', async t => {
    t.mock.timers.enable({ apis: ['Date', 'setTimeout', 'setInterval'] });
    const call = await enabled();
    const pending = Promise.withResolvers<boolean>();
    call.gate(() => pending.promise);
    call.press('hold');
    t.mock.timers.tick(2000);
    pending.resolve(true);
    await call.settle();
    assert.deepEqual(call.requests, []);
    assert.deepEqual(call.said.at(-1), ['ended', 'connect_failed']);
    assert.equal(call.asked('/placed/leave').length, 1);
  });

  test('a replacement keeps media closed and discards a late hold reply from the original call', async () => {
    const call = await enabled();
    try {
      const pending = Promise.withResolvers<Doc>();
      call.reply(() => pending.promise);
      call.press('hold');
      await call.settle();
      await call.push(call.link, 'call/replacement', replacement('attach'));
      pending.resolve(accepted);
      await call.settle();
      assert.equal(call.state()?.phase, 'replaced');
      assert.deepEqual(call.media, [true, true]);
      call.press('resume');
      assert.deepEqual(call.requests, [hold]);
      call.press('back');
      await call.settle();
      assert.deepEqual(call.media, [true, true, false]);
    } finally { await call.leave(); }
  });

  test('keeps mirrored holds and the playback bot out of the roster until the peer state settles', async t => {
    t.mock.timers.enable({ apis: ['Date', 'setTimeout', 'setInterval'] });
    for (const remains of [false, true]) {
      const call = await enabled();
      try {
        const roster = (direction: string) => call.push(call.link, 'conversation/rosterUpdate', { participants: {
          '8:orgid:bob': { details: { displayName: 'Bob' }, endpoints: { a: { call: { mediaStreams: [{ type: 'audio', direction }] } } } },
          '28:music': member('Music', false),
        } });
        call.press('hold');
        await call.settle();
        await roster('inactive');
        assert.equal(call.heldBy(), null);
        assert.deepEqual(call.window.members, ['8:orgid:bob']);
        call.press('resume');
        await call.settle();
        t.mock.timers.tick(300);
        if (!remains) await roster('sendrecv');
        assert.equal(call.heldBy(), null);
        t.mock.timers.tick(1700);
        await call.settle();
        assert.equal(call.heldBy(), remains ? 'Bob' : null);
      } finally { await call.hangUp(); }
    }
  });
});

describe('this side shares its screen in a Teams call', () => {
  const withBob = async (listed = true) => {
    const call = await placed();
    await call.pickUp(call.link, 'placed');
    if (listed) await call.push(call.link, 'conversation/rosterUpdate', { participants: { '8:orgid:bob': member('Bob', false) } });
    return {
      ...call,
      takesOffer: () => call.push(call.link, 'call/mediaAnswer', { mediaAnswer: { mediaContent: { blob: ANSWER } } }),
      offered: (sdp: string, answer: string) => call.push(call.link, 'call/mediaRenegotiation', { mediaNegotiation: { mediaContent: { blob: sdp }, links: { mediaAnswer: `${HOST}/placed/${answer}` } } }),
    };
  };
  const inMeeting = async (described: boolean) => {
    const call = await placed(true);
    await call.pickUp(call.link, 'placed');
    const describes = () => call.push(call.link, 'call/mediaAcknowledgement', { mediaAcknowledgement: { links: { updateMediaDescriptions: `${HOST}/placed/describe` } } });
    if (described) await describes();
    return { ...call, describes, roster: (participants: Doc) => call.push(call.link, 'conversation/rosterUpdate', { participants }) };
  };

  test('a move retires both callbacks even after this side offers again', async () => {
    const call = await withBob();
    try {
      await call.shares(true);
      const old = call.asked('/placed/offer')[0];
      await call.offered(ANSWER, 'moved');
      const stale = { mediaAnswer: {
        mediaContent: { blob: ANSWER, contentType: 'application/sdp-ngc-1.0' },
        links: { mediaAcknowledgement: HOST + '/stale', mediaRenegotiation: HOST + '/wrong' },
      } };
      await call.push(call.link, 'call/mediaAnswer', stale);
      call.offers();
      await call.settle();
      const next = call.asked('/placed/offer')[1];
      assert.equal(at(next, 'mediaNegotiation.mediaContent.contentType'), 'application/sdp-ngc-0.5');
      const current = at(next, 'mediaNegotiation.links.mediaAnswer');
      assert.notEqual(current, at(old, 'mediaNegotiation.links.mediaAnswer'));
      await call.push(at(old, 'mediaNegotiation.links.rejection'), 'call/rejection', { mediaNegotiationFailure: { code: 488 } });
      await call.push(at(old, 'mediaNegotiation.links.mediaAnswer'), 'call/mediaAnswer', stale);
      assert.equal(call.asked('/stale').length, 0);
      assert.equal(call.share.accepted, false);
      assert.deepEqual(call.share.ended, []);
      await call.push(current, 'call/mediaAnswer', { mediaAnswer: { mediaContent: { blob: ANSWER } } });
      assert.equal(call.share.accepted, true);
      await call.shares(false);
      assert.equal(at(call.asked('/placed/offer')[2], 'mediaNegotiation.mediaContent.contentType'), 'application/sdp-ngc-0.5');
    } finally {
      await call.hangUp();
    }
  });

  test('a 406 during a move retries on the new leg, then stops on success', async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout', 'setInterval', 'Date'] });
    const call = await inMeeting(true);
    try {
      call.refuses.set('/placed/describe', 406);
      await call.shares(true);
      for (let i = 0; i < 5; i++) { t.mock.timers.tick(2000); await call.settle(); }
      assert.equal(call.asked('/placed/describe').length, 6);
      await call.push(call.link, 'call/mediaAcknowledgement', { mediaAcknowledgement: {
        links: { updateMediaDescriptions: HOST + '/moved/describe' },
      } });
      t.mock.timers.tick(2000);
      await call.settle();
      assert.equal(call.share.accepted, true);
      t.mock.timers.tick(31_000);
      await call.settle();
      assert.equal(call.asked('/moved/describe').length, 1);
    } finally {
      await call.hangUp();
    }
  });

  test('a refused description stops after 30 seconds for 406, five conflicts or one permanent error', async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout', 'setInterval', 'Date'] });
    for (const [status, posts, seconds] of [[406, 15, 30], [491, 5, 8], [403, 1, 0]] as const) {
      const call = await inMeeting(true);
      try {
        call.refuses.set('/placed/describe', status);
        await call.shares(true);
        for (let i = 0; i < seconds; i += 2) {
          assert.deepEqual(call.share.ended, []);
          t.mock.timers.tick(2000);
          await call.settle();
        }
        assert.equal(call.asked('/placed/describe').length, posts);
        assert.deepEqual(call.share.ended, [{ why: 'refused' }]);
        call.refuses.clear();
        await call.shares(true);
        assert.equal(call.share.accepted, true);
      } finally {
        await call.hangUp();
      }
    }
  });

  test('it is taken once Teams answers its offer, and one refused ends', async () => {
    const call = await withBob();
    await call.shares(true);
    assert.ok(saysSharing(call.asked('/placed/offer')[0]));
    assert.equal(call.share.accepted, false);
    await call.takesOffer();
    assert.equal(call.share.accepted, true);
    await call.shares(false);
    await call.takesOffer();
    await call.shares(true);
    await call.push(call.link, 'call/rejection', { mediaNegotiationFailure: { code: 488 } });
    assert.deepEqual(call.share.ended, [{ why: 'refused' }]);
    await call.hangUp();
  });

  test('pressed while Teams is busy, it goes out once the other side offered', async () => {
    const call = await withBob();
    call.refuses.set('/placed/offer', 491);
    await call.shares(true);
    await new Promise((resolve) => setTimeout(resolve, 1600));
    assert.ok(call.said.includes('again'));
    call.offers();
    await call.settle();
    assert.deepEqual(call.share, { on: true, accepted: false, ended: [] });
    call.refuses.clear();
    await call.offered(ANSWER, 'answer');
    call.offers();
    await call.settle();
    assert.ok(saysSharing(call.asked('/placed/offer').at(-1)));
    await call.takesOffer();
    assert.equal(call.share.accepted, true);
    await call.hangUp();
  });

  test('taken back while Teams is busy, nothing more goes out', async () => {
    const call = await withBob();
    call.refuses.set('/placed/offer', 491);
    await call.shares(true);
    call.share.on = false;
    await new Promise((resolve) => setTimeout(resolve, 1600));
    assert.ok(!call.said.includes('again') && call.said.includes('rejected'));
    assert.deepEqual(call.share.ended, []);
    await call.hangUp();
  });

  test("the other side's shows whatever the list of people says", async () => {
    const recorder = { '28:recorder': member('Recorder', false), '8:orgid:bob': member('Bob', false) };
    const call = await withBob(false);
    await call.offered(SHARING, 'theirs');
    assert.deepEqual(call.window, { members: ['8:orgid:bob'], screens: ['8:orgid:bob'] });
    await call.push(call.link, 'conversation/rosterUpdate', { participants: recorder });
    assert.deepEqual(call.window, { members: ['28:recorder', '8:orgid:bob'], screens: ['8:orgid:bob'] });
    await call.hangUp();
    const listed = await withBob(false);
    await listed.push(listed.link, 'conversation/rosterUpdate', { participants: recorder });
    await listed.offered(SHARING, 'theirs');
    assert.deepEqual(listed.window.screens, ['8:orgid:bob']);
    await listed.hangUp();
  });

  test('a hold ends it, and taking the call back does not start it again', async () => {
    const call = await withBob();
    await call.shares(true);
    await call.takesOffer();
    await call.offered(HELD, 'held');
    assert.equal(call.heldBy(), 'Bob');
    assert.deepEqual(call.share.ended, [{ why: 'held' }]);
    assert.ok(!saysSharing(call.asked('/placed/held')[0]));
    await call.takesOffer();
    await call.offered(ANSWER, 'resumed');
    assert.equal(call.heldBy(), null);
    assert.ok(!saysSharing(call.asked('/placed/resumed')[0]));
    assert.equal(call.share.on, false);
    await call.hangUp();
  });

  const audio = (direction: string) => ({ call: { mediaStreams: [{ type: 'audio', direction, serverMuted: true }] } });

  test('a hosted one-to-one needs inactive audio on every device to end a share', async () => {
    const call = await withBob();
    try {
      await call.push(call.link, 'call/mediaRenegotiation', { mediaNegotiation: {
        mediaContent: { blob: SERVER, newOffer: true }, links: { mediaAnswer: `${HOST}/placed/server` },
      } });
      await call.shares(true);
      const roster = (sequenceNumber: number, device: Doc) => call.push(call.link, 'conversation/rosterUpdate', {
        sequenceNumber, participants: {
          '8:orgid:bob': { endpoints: { a: audio('inactive'), b: device } },
          '28:recorder': { endpoints: { c: audio('sendrecv') } },
        },
      });
      await roster(1, { call: {} });
      await roster(2, audio('sendrecv'));
      await roster(1, audio('inactive'));
      assert.equal(call.heldBy(), null);
      assert.equal(call.share.on, true);
      await roster(3, audio('inactive'));
      assert.equal(call.heldBy(), 'Bob');
      assert.deepEqual(call.share.ended, [{ why: 'held' }]);
      await roster(4, { call: {} });
      assert.equal(call.heldBy(), 'Bob');
      await roster(5, audio('recvonly'));
      assert.equal(call.heldBy(), null);
      assert.equal(call.share.on, false);
    } finally {
      await call.leave();
    }
  });

  test('only an explicit successful audio playback retarget holds the call', async () => {
    const call = await withBob();
    try {
      await call.shares(true);
      await call.takesOffer();
      const retarget = (result: Doc) => call.push(call.link, 'call/retargetCompletion', { retargetCompletion: { retargetCompleted: result } });
      await retarget({ audioBotType: 'audioPlayback' });
      await retarget({ code: 404, audioBotType: 'audioPlayback' });
      await retarget({ code: 0 });
      assert.equal(call.share.on, true);
      await retarget({ code: 0, audioBotType: 'audioPlayback' });
      assert.equal(call.heldBy(), 'Bob');
      assert.deepEqual(call.share.ended, [{ why: 'held' }]);
    } finally {
      await call.leave();
    }
  });

  test('a meeting marks the held person and leaves our share running', async () => {
    const call = await inMeeting(true);
    try {
      await call.shares(true);
      await call.roster({ '8:orgid:bob': { details: { displayName: 'Bob' }, endpoints: { a: audio('inactive') } } });
      assert.deepEqual(call.said.filter(Array.isArray).at(-1), [{ id: '8:orgid:bob', name: 'Bob', muted: true, held: true }]);
      assert.equal(call.heldBy(), null);
      assert.equal(call.share.on, true);
      await call.roster({ '8:orgid:bob': { endpoints: { a: audio('sendrecv') } } });
      assert.deepEqual(call.said.filter(Array.isArray).at(-1), [{ id: '8:orgid:bob', name: 'Bob', muted: true }]);
    } finally {
      await call.leave();
    }
  });

  test("the other side's ends it, and theirs still there does not end one started since", async () => {
    const call = await withBob();
    await call.shares(true);
    await call.takesOffer();
    await call.offered(SHARING, 'taken');
    assert.deepEqual(call.share.ended, [{ why: 'taken', name: 'Bob' }]);
    assert.ok(!saysSharing(call.asked('/placed/taken')[0]));
    await call.shares(true);
    await call.offered(SHARING, 'again');
    assert.equal(call.share.ended.length, 1);
    assert.ok(saysSharing(call.asked('/placed/again')[0]));
    await call.hangUp();
  });

  test('one a hosted call gives no way to announce ends after five seconds, one announced meanwhile stays', async () => {
    const [lost, kept] = [await inMeeting(false), await inMeeting(false)];
    const pressed = Date.now();
    await Promise.all([lost.shares(true), kept.shares(true)]);
    await new Promise((resolve) => setTimeout(resolve, 4300));
    assert.deepEqual([lost.share.ended.length, lost.share.accepted], [0, false]);
    await kept.describes();
    while (lost.share.ended.length === 0 && Date.now() - pressed < 7000) await new Promise((resolve) => setTimeout(resolve, 50));
    assert.deepEqual(lost.share.ended, [{ why: 'refused' }]);
    assert.ok(Date.now() - pressed >= 4900);
    assert.deepEqual([kept.share.ended, kept.share.accepted], [[], true]);
    await Promise.all([lost.hangUp(), kept.hangUp()]);
  });

  test('in a hosted call a share is asked for until it plays', async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout', 'setInterval', 'Date'] });
    const call = await inMeeting(false);
    call.refuses.set('/placed/video', 500);
    await call.push(call.link, 'call/mediaAcknowledgement', { mediaAcknowledgement: { links: { controlVideoStreaming: `${HOST}/placed/video` } } });
    await call.push(call.link, 'call/mediaRenegotiation', { mediaNegotiation: { mediaContent: { blob: SERVER }, links: { mediaAnswer: `${HOST}/placed/server` } } });
    const posted = () => call.asked('/placed/video').map((body) => at(body, 'controlVideoStreaming.controlInfo.sourceId'));
    const pass = async (seconds: number, pictures = 0, packets = 0) => {
      for (let i = 0; i < seconds; i++) { t.mock.timers.tick(1000); call.screenIs(pictures, packets); await call.settle(); }
    };
    await call.roster({ '8:orgid:bob': { details: { displayName: 'Bob' }, endpoints: { b: screen(9, true) } } });
    assert.deepEqual(call.wanted, [9]);
    await pass(8);
    assert.deepEqual([call.wanted, posted()], [[9, 9, 9], [9, 9, 9]], "near 2 and 6 s, the link's refusal stopping nothing");
    await call.roster({ '8:orgid:carl': { details: { displayName: 'Carl' }, endpoints: { c: screen(12, true) } } });
    await pass(7);
    assert.deepEqual(call.wanted.slice(3), [null, 12, 12, 12].map((id) => id ?? -1), 'only the newest from then on');
    assert.deepEqual(call.window.screens, ['8:orgid:carl']);
    await pass(20, 1, 30);
    assert.equal(call.wanted.length, 7, 'not after the picture');
    await call.hangUp();
  });

  test("in a hosted call the server's wish for a fresh picture is obeyed", async (t) => {
    t.mock.timers.enable({ apis: ['setTimeout', 'setInterval', 'Date'] });
    const call = await inMeeting(true);
    await call.push(call.link, 'call/mediaRenegotiation', { mediaNegotiation: { mediaContent: { blob: SERVER }, links: { mediaAnswer: `${HOST}/placed/server` } } });
    await call.shares(true);
    await call.roster({ [ME]: { endpoints: { [String(at(call.first, 'participants.from.endpointId'))]: screen(612, true) } } });
    const wish = (sequenceNumber: number, sourceId: number, fmtParams: string) =>
      call.push(call.link, 'call/controlVideoStreaming', { controlVideoStreaming: { sequenceNumber, controlInfo: [{ control: 0, sourceId, fmtParams }] } });
    const pass = async (ms: number) => { t.mock.timers.tick(ms); await call.settle(); };
    const format = 'KeyFrame=1;max-fs=3600;max-fps=1500;max-br=900', whole = { blocks: 3600, rate: 15, bits: 900, fresh: true };
    await wish(6, 600, format);
    for (let i = 0; i < 3; i++) { await wish(7, 612, format); await pass(60); }
    assert.deepEqual(call.taken, [whole]);
    await wish(8, 612, format);
    await pass(200);
    assert.equal(call.taken.length, 1, 'complete pictures are kept apart');
    await pass(200);
    assert.deepEqual(call.taken, [whole, whole]);
    const body = new TextEncoder().encode('[{"type":"vdclc","sourceId":612,"fmtParamsList":["max-fs=0"]}]');
    call.hears(Uint8Array.from([0x10, 0x0f, 0x92, 0, 1, 0, 0xff, 0xff, 0xff, 0xfc, 1, 0, 0, 0, 0xd5, 1, ...body]));
    await call.settle();
    assert.deepEqual(call.taken[2], { blocks: 0, rate: null, bits: null, fresh: false });
    assert.deepEqual([call.share.on, call.share.ended], [true, []], 'a pause ends nothing');
    await call.hangUp();
  });

  test('in a hosted call the later share stays', async () => {
    const call = await inMeeting(true);
    const endpoint = String(at(call.first, 'participants.from.endpointId'));
    const me = (sharing: boolean) => ({ endpoints: { [endpoint]: screen(3, sharing) } });
    const carl = '8:orgid:carl';
    await call.roster({ [ME]: me(false), [carl]: member('Carl', false) });
    await call.shares(true);
    assert.equal(call.share.accepted, true);
    await call.roster({ [carl]: member('Carl', true) });
    await call.roster({ [carl]: member('Carl', false), [ME]: me(true) });
    assert.deepEqual(call.share.ended, [], 'Carl shared a moment before: his client gives way');
    await call.roster({ [carl]: member('Carl', true) });
    assert.deepEqual(call.share.ended, [{ why: 'taken', name: 'Carl' }]);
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
