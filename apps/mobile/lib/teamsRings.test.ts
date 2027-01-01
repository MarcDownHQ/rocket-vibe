import assert from 'node:assert/strict';
import { test, type TestContext } from 'node:test';
import { gzipSync } from 'node:zlib';

import { callSignal } from '@rocket-vibe/provider-teams';
import { CALL_COLLECTION, callPush, type CallPush } from '@rocket-vibe/provider-teams/trouter';
import type { DdpEvent } from '@rocket-vibe/provider-api/ddp';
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
    assert.deepEqual(actions, ['ring Ada 45000']);
    t.mock.timers.tick(4000);
    rings.receive(back, event(evt));
    rings.receive(back, event(107));
    assert.deepEqual(actions, ['ring Ada 45000', 'stop teams-1']);
    assert.equal(rings.read(), null);
    assert.equal(rings.accept('teams-1'), false);
  });
}

test('returning at two seconds moves the ring and keeps the original deadline', t => {
  const { rings, actions, back, front } = setup(t);
  rings.receive(back, event(107));
  t.mock.timers.tick(2000);
  rings.foreground(front);
  assert.deepEqual(actions, ['ring Ada 45000', 'stop teams-1']);
  assert.equal(rings.prompt()?.callerName, 'Ada');
  rings.receive(front, event(107));
  rings.foreground(null);
  assert.equal(rings.prompt(), null);
  assert.equal(actions.at(-1), 'ring Ada 43000');
  t.mock.timers.tick(43_000);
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
  assert.deepEqual(actions, ['ring Ada 45000', 'stop teams-1', 'decline ' + room, 'ring Ada 45000']);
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
  assert.deepEqual(actions, ['ring Ada 45000', 'stop teams-1']);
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
  assert.deepEqual(actions, ['ring Ada 45000', 'stop teams-1', 'ring Ada 40000']);
  rings.decline('teams-1');
  t.mock.timers.tick(39999);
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
    assert.deepEqual(actions, end === 115 ? ['ring Ada 45000'] : ['ring Ada 45000', 'missed c-2']);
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
