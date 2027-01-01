import assert from 'node:assert/strict';
import { test, type TestContext } from 'node:test';
import { gzipSync } from 'node:zlib';

import { callSignal } from '@rocket-vibe/provider-teams';
import { CALL_COLLECTION, callPush, type CallPush } from '@rocket-vibe/provider-teams/trouter';
import type { DdpEvent } from '@rocket-vibe/provider-api/ddp';
import { CallAttempt } from './callAttempt.ts';
import { TeamsRings } from './teamsRings.ts';

const me = '8:orgid:me';
const caller = '8:orgid:caller';
const event = (evt: number, id = 'c-1') => {
  const cp = evt === 107 ? {
    callNotification: { from: { id: caller, displayName: 'Ada' }, links: { attach: 'https://x/attach' } },
    conversationInvitation: { conversationController: 'https://x/conv' },
    debugContent: { callId: id },
  } : { correlationId: id };
  const push = callPush({ body: { evt, cp: gzipSync(JSON.stringify(cp)).toString('base64') } });
  assert.ok(push);
  return { collection: CALL_COLLECTION, eventKey: '', args: [push] };
};

function setup(t: TestContext) {
  t.mock.timers.enable({ apis: ['Date', 'setTimeout'] });
  const actions: string[] = [];
  let enabled = true;
  let serial = 0;
  const rings = new TeamsRings({
    id: () => 'teams-' + ++serial,
    enabled: () => enabled,
    show: (ring, ms) => actions.push(`ring ${ring.callerName} ${ms}`),
    dismiss: id => actions.push('stop ' + id),
    declineFailed: () => actions.push('decline failed'),
    missed: ring => actions.push('missed ' + ring.messageId),
  });
  const source = (accountId = me) => {
    const received: DdpEvent[] = [];
    return {
      identity: { kind: 'teams' as const, origin: 'https://teams.test', accountId, instanceId: null, generation: null },
      callSignal(e: DdpEvent) {
        received.push(e);
        return callSignal(e.args[0] as CallPush, accountId);
      },
      calls: { decline: async (room: string) => { actions.push('decline ' + room); } },
      received,
    };
  };
  return { rings, actions, back: source(), front: source(), other: source('8:orgid:other'),
    off() { enabled = false; rings.refresh(); } };
}

for (const evt of [115, 116]) {
  test(`one native Teams ring until event ${evt} at four seconds`, t => {
    const { rings, actions, back, other } = setup(t);
    rings.receive(back, event(107));
    rings.receive(back, event(107));
    rings.receive(other, event(evt));
    rings.receive(back, event(evt, 'other'));
    assert.equal(rings.prompt(), null);
    assert.deepEqual(actions, ['ring Ada 60000']);
    t.mock.timers.tick(4000);
    rings.receive(back, event(evt));
    rings.receive(back, event(107));
    assert.deepEqual(actions, ['ring Ada 60000', 'stop teams-1']);
    assert.equal(rings.read(), null);
    assert.equal(rings.accept('teams-1'), false);
  });
}

test('an invitation still rings at 50 seconds and pickup elsewhere ends it immediately', t => {
  const { rings, actions, back } = setup(t);
  rings.receive(back, event(107));
  t.mock.timers.tick(50_000);
  assert.equal(rings.read()?.messageId, 'c-1');
  rings.receive(back, event(115));
  assert.equal(rings.read(), null);
  t.mock.timers.tick(10_000);
  assert.deepEqual(actions, ['ring Ada 60000', 'stop teams-1']);
});

test('returning at two seconds moves the ring and keeps the original deadline', t => {
  const { rings, actions, back, front } = setup(t);
  rings.receive(back, event(107));
  t.mock.timers.tick(2000);
  rings.foreground(front);
  assert.deepEqual(actions, ['ring Ada 60000', 'stop teams-1']);
  assert.equal(rings.prompt()?.callerName, 'Ada');
  rings.receive(front, event(107));
  rings.foreground(null);
  assert.equal(rings.prompt(), null);
  assert.equal(actions.at(-1), 'ring Ada 58000');
  t.mock.timers.tick(57_999);
  assert.equal(rings.read()?.id, 'teams-1');
  t.mock.timers.tick(1);
  assert.equal(actions.at(-1), 'stop teams-1');
  assert.equal(rings.read(), null);
});

test('accept takes the exact offer once on the right account after the watcher closes', t => {
  const { rings, back, front, other } = setup(t);
  const offer = event(107);
  rings.receive(back, offer);
  const room = rings.read()!.rid;
  assert.equal(rings.take('teams-1', front, room), false);
  assert.equal(rings.accept('other'), false);
  assert.equal(rings.accept('teams-1'), true);
  rings.foreground(front);
  assert.equal(rings.prompt(), null);
  assert.equal(rings.take('teams-1', other, room), false);
  assert.equal(rings.take('teams-1', front, 'wrong'), false);
  assert.equal(rings.take('teams-1', front, room), true);
  assert.deepEqual(front.received, [offer]);
  assert.equal(rings.take('teams-1', front, room), false);
});

test('an end during pickup prevents a stale answer, including from the new socket', t => {
  const { rings, back, front } = setup(t);
  rings.receive(back, event(107));
  const room = rings.read()!.rid;
  rings.accept('teams-1');
  rings.foreground(front);
  rings.receive(front, event(115));
  assert.equal(rings.take('teams-1', front, room), false);
});

test('decline uses the original connection once and ignores expired notification actions', t => {
  const { rings, actions, back } = setup(t);
  rings.receive(back, event(107));
  const room = rings.read()!.rid;
  rings.decline('teams-1');
  rings.receive(back, event(107, 'c-2'));
  rings.decline('teams-1');
  assert.equal(rings.read()?.id, 'teams-2');
  assert.deepEqual(actions, ['ring Ada 60000', 'stop teams-1', 'decline ' + room, 'ring Ada 60000']);
  rings.forget(back);
  assert.equal(actions.at(-1), 'stop teams-2');
});

test('disabling reception clears the system ring and still allows foreground calls', t => {
  const { rings, actions, back, front, off } = setup(t);
  rings.receive(back, event(107));
  off();
  rings.receive(back, event(107, 'c-2'));
  assert.equal(rings.read(), null);
  rings.foreground(front);
  rings.receive(front, event(107, 'c-2'));
  assert.equal(rings.prompt()?.callerName, 'Ada');
  rings.foreground(null);
  assert.equal(rings.read(), null);
  assert.deepEqual(actions, ['ring Ada 60000', 'stop teams-1']);
});

test('a late invitation stays over after handoff while another account and the next call still ring', t => {
  const { rings, back, front, other } = setup(t);
  rings.receive(back, event(116, 'late'));
  t.mock.timers.tick(400);
  rings.foreground(front);
  rings.receive(front, event(107, 'late'));
  assert.equal(rings.read(), null);
  assert.deepEqual(front.received, []);
  t.mock.timers.tick(600);
  rings.receive(front, event(107, 'next'));
  assert.equal(rings.prompt()?.messageId, 'next');
  rings.receive(front, event(115, 'next'));
  rings.receive(other, event(107, 'late'));
  assert.equal(rings.read()?.user, other.identity.accountId);
});

test('the most recent 200 distinct ends are remembered', t => {
  const { rings, back } = setup(t);
  for (let i = 0; i <= 200; i++) rings.receive(back, event(115, String(i)));
  rings.receive(back, event(116, '200'));
  rings.receive(back, event(107, '1'));
  assert.equal(rings.read(), null);
  rings.receive(back, event(107, '0'));
  assert.equal(rings.read()?.messageId, '0');
});

test('an invitation without an answer still rings and can only be declined', t => {
  const { rings, back, actions } = setup(t);
  const offer = event(107);
  const push = offer.args[0]!;
  assert.ok(push.kind === 'ring');
  rings.receive(back, { ...offer, args: [{ ...push, callerMri: '4:+15550100', callerName: null, answer: null }] });
  assert.equal(rings.read()?.callerName, '+15550100');
  assert.equal(rings.accept('teams-1'), false);
  rings.decline('teams-1');
  assert.equal(actions.at(-1), 'decline teams-ring:c-1');
});

test('a waiting call gets only the time left on its original invitation', t => {
  const { rings, actions, back, front } = setup(t);
  rings.receive(back, event(107));
  t.mock.timers.tick(5000);
  rings.receive(back, event(107, 'c-2'));
  rings.receive(front, event(107, 'c-2'));
  assert.equal(rings.read()?.messageId, 'c-1');
  t.mock.timers.tick(5000);
  rings.receive(front, event(116));
  assert.equal(rings.read()?.messageId, 'c-2');
  assert.deepEqual(actions, ['ring Ada 60000', 'stop teams-1', 'ring Ada 55000']);
  rings.decline('teams-1');
  t.mock.timers.tick(54999);
  assert.equal(rings.read()?.id, 'teams-2');
  t.mock.timers.tick(1);
  assert.equal(rings.read(), null);
  assert.deepEqual(actions.slice(-2), ['stop teams-2', 'missed c-2']);
});

for (const end of [115, 116]) {
  test(`event ${end} retires just the waiting invitation, even across sockets`, t => {
    const { rings, back, front, actions } = setup(t);
    rings.receive(back, event(107));
    t.mock.timers.tick(5000);
    rings.receive(back, event(107, 'c-2'));
    t.mock.timers.tick(3000);
    rings.receive(front, event(end, 'c-2'));
    rings.receive(back, event(116, 'c-2'));
    assert.equal(rings.read()?.messageId, 'c-1');
    assert.deepEqual(actions, end === 115 ? ['ring Ada 60000'] : ['ring Ada 60000', 'missed c-2']);
    t.mock.timers.tick(2000);
    rings.receive(front, event(116));
    assert.equal(rings.read(), null);
    assert.equal(actions.at(-1), 'stop teams-1');
  });
}

test('declining or taking one invitation promotes the next for the correct account', t => {
  const { rings, back, front, other, actions } = setup(t);
  rings.receive(back, event(107));
  rings.receive(other, event(107));
  rings.receive(front, event(107, 'c-3'));
  rings.decline('teams-1');
  assert.equal(rings.read()?.user, other.identity.accountId);
  assert.ok(rings.accept('teams-2'));
  assert.ok(rings.take('teams-2', other, rings.read()!.rid));
  assert.equal(rings.read()?.messageId, 'c-3');
  rings.forget(front);
  assert.equal(rings.read(), null);
  assert.equal(actions.some(action => action.startsWith('missed')), false);
});

test('a live call gets a single missed notice, none on decline or pickup elsewhere', async t => {
  const { rings, actions, front } = setup(t);
  rings.foreground(front);
  rings.inCall('first', async () => assert.fail('unexpected switch'));
  rings.receive(front, event(107, 'missed'));
  assert.equal(rings.prompt()?.replacing, 'first');
  assert.equal(rings.accept('teams-1'), false);
  t.mock.timers.tick(60000);
  rings.receive(front, event(116, 'missed'));
  rings.receive(front, event(107, 'declined'));
  const declined = rings.read()!.callId;
  rings.decline('teams-2');
  rings.receive(front, event(107, 'other'));
  const moved = event(116, 'other');
  rings.receive(front, { ...moved, args: [{ ...moved.args[0], answeredElsewhere: true }] });
  await rings.answerWaiting('teams-3');
  assert.deepEqual(actions, ['missed missed', 'decline ' + declined]);
});

test('a waiting action is tied to one engine room, including a background invitation', async t => {
  const { rings, front, other } = setup(t);
  rings.foreground(front);
  const picked: string[] = [];
  const source = { ...other, calls: { ...other.calls, answerExternal: async () => {} } };
  const end = rings.inCall('first', async () => assert.fail('stale answer'));
  rings.receive(source, event(107));
  const old = rings.read()!.id;
  end();
  rings.inCall('new', async (ring, answer) => {
    assert.equal(answer, source.calls.answerExternal);
    picked.push(ring.messageId);
  });
  const fresh = rings.read()!.id;
  assert.notEqual(fresh, old);
  await rings.answerWaiting(old);
  assert.deepEqual(picked, []);
  await rings.answerWaiting(fresh);
  await rings.answerWaiting(fresh);
  assert.deepEqual(picked, ['c-1']);
});

test('refused attachment preserves a muted or open microphone, successful pickup leaves once', async t => {
  const { rings, front } = setup(t);
  let room: string | null = 'first';
  let microphone = false;
  const left: string[] = [];
  const voice = {
    snapshot: () => ({ room, microphone }),
    disconnect: async () => { if (room) left.push(room); room = null; microphone = false; },
  };
  let attach = Promise.resolve();
  const source = { ...front, calls: { ...front.calls, answerExternal: async () => { await attach; } } };
  rings.foreground(source);
  rings.inCall('first', async ring => {
    const next = new CallAttempt(voice, ring.id);
    await next.answerWaiting(async () => {
      await source.calls.answerExternal();
      assert.equal(await next.open(async () => {
        await voice.disconnect();
        room = ring.id;
        microphone = true;
        return true;
      }, ring.replacing), true);
    });
  });
  for (const enabled of [false, true]) {
    microphone = enabled;
    rings.receive(source, event(107, 'refusal-' + enabled));
    attach = Promise.reject(new Error('404'));
    await assert.rejects(rings.answerWaiting(rings.read()!.id), /404/);
    assert.deepEqual(voice.snapshot(), { room: 'first', microphone: enabled });
    assert.deepEqual(left, []);
  }
  rings.receive(source, event(107, 'pickup'));
  const id = rings.read()!.id;
  const done = Promise.withResolvers<void>();
  attach = done.promise;
  const answering = rings.answerWaiting(id);
  await rings.answerWaiting(id);
  rings.receive(source, event(107, 'third'));
  assert.equal(rings.read(), null);
  assert.deepEqual(left, []);
  done.resolve();
  await answering;
  assert.deepEqual(left, ['first']);
  assert.equal(room, id);
  assert.equal(rings.read()?.messageId, 'third');
});

test('a failed decline is reported once without dismissing the next caller', async t => {
  const { rings, actions, front } = setup(t);
  const source = { ...front, calls: { decline: async () => { throw new Error('network'); } } };
  rings.foreground(source);
  rings.receive(source, event(107, 'first'));
  rings.receive(source, event(107, 'second'));
  rings.decline('teams-1');
  rings.decline('teams-1');
  await Promise.resolve();
  assert.deepEqual(actions, ['decline failed']);
  assert.equal(rings.prompt()?.messageId, 'second');
});
