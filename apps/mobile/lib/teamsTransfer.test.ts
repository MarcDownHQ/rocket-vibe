import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { TransferAction } from '@rocket-vibe/provider-api/calls';
import { translate, type TranslateFn } from '../ui/messages.ts';
import { teamsHold } from './teamsHold.ts';
import { teamsTransfer, transferResult, transferTargets, type CallTransfer } from './teamsTransfer.ts';

const me = '8:orgid:me';
const peer = '8:orgid:bob';
const cal = { id: '8:orgid:cal', name: 'Cal', detail: 'cal@example.org' };
const t: TranslateFn = (key, params) => translate('en', key, params);

test('the picker excludes either participant, bots, phones, malformed and duplicate accounts', () => {
  const people = ['8:orgid:ME', '8:orgid:BOB', '28:bot', '4:+15550111', '8:orgid:', '', '8:orgid:cal/x', cal.id, '8:orgid:CAL']
    .map(id => ({ ...cal, id }));
  assert.deepEqual(transferTargets(people, me, peer), [cal]);
});

test('transfer requires native hold and rejects a stale picker after a call or peer change', () => {
  let room = 'call';
  const snapshot = () => ({ room, state: 'connected' });
  const views: (CallTransfer | null)[] = [];
  const actions: TransferAction[] = [];
  const show = (state: CallTransfer | null) => views.push(state);
  assert.equal(teamsHold({ snapshot }, room, () => true, () => {}, show), undefined);
  const control = teamsHold({ snapshot, setCallHeld: async () => true }, room, () => true, () => {}, show)!.transfer!;
  const stop = control.listen(action => actions.push(action));
  control.show({ phase: 'available', peer });
  views.at(-1)!.choose();
  control.show({ phase: 'preparing', peer });
  views.at(-1)!.send(cal);
  views.at(-1)!.cancel();
  control.show({ phase: 'choosing', peer });
  const old = views.at(-1)!;
  control.show({ phase: 'choosing', peer: '8:orgid:other' });
  old.send(cal);
  room = 'other';
  views.at(-1)!.send(cal);
  control.show({ phase: 'failed', peer, target: cal.id });
  assert.equal(views.at(-1)?.state.phase, 'choosing');
  room = 'call';
  stop();
  views.at(-1)!.send(cal);
  assert.deepEqual(actions, [{ kind: 'choose' }, { kind: 'cancel' }]);
});

test('confirmation sends only the work ID once and keeps the selected name through completion', () => {
  const actions: TransferAction[] = [];
  const views: (CallTransfer | null)[] = [];
  let connected = false;
  const control = teamsTransfer('call', () => true, () => connected, view => views.push(view));
  control.listen(action => {
    actions.push(action);
    if (action.kind === 'send') control.show({ phase: 'waiting', peer, target: action.target });
  });
  control.show({ phase: 'choosing', peer });
  const picker = views.at(-1)!;
  picker.send(cal);
  assert.equal(actions.length, 0);
  connected = true;
  picker.send(cal);
  picker.send(cal);
  views.at(-1)!.cancel();
  assert.deepEqual(actions, [{ kind: 'send', target: cal.id }]);
  for (const phase of ['waiting', 'calling', 'failed'] as const) {
    control.show({ phase, peer, target: cal.id });
    assert.equal(views.at(-1)!.name, 'Cal');
    assert.equal(transferResult(t, views.at(-1)!), null);
  }
  views.at(-1)!.choose();
  assert.deepEqual(actions.at(-1), { kind: 'choose' });
  control.show({ phase: 'transferred', peer, target: cal.id });
  assert.equal(transferResult(t, views.at(-1)!), 'Transferred to Cal');
  control.show({ phase: 'unknown', peer, target: cal.id });
  assert.equal(transferResult(t, views.at(-1)!), 'The transfer to Cal was accepted. We couldn’t confirm whether they answered.');
});
