import assert from 'node:assert/strict';
import { test } from 'node:test';

import { legLinksOf, type Doc } from './calling.ts';
import { LocalHold } from './hold.ts';
import { BlindTransfer, type TransferRequest } from './transfer.ts';

const me = { mri: '8:orgid:me', name: 'Me', endpoint: 'e', participant: 'p', surl: 'https://t/', random: 'r' };
const peer = '8:orgid:bea';
const target = '8:orgid:cal';
const url = 'https://cc.skype.com/transfer';
const leg = legLinksOf({ links: { hold: 'https://cc.skype.com/hold', transfer: url } });
let sequence = 0;
const newId = () => String(++sequence);

function hold(success = true) {
  const local = new LocalHold();
  const id = local.begin(true, leg)!;
  assert.ok(local.prepared(id, true, me, leg));
  local.reply(id, success ? { ok: { holdResponse: { links: { resume: 'https://cc.skype.com/resume' } } } } : { error: 403 }, me);
  return local;
}

function start() {
  const transfer = new BlindTransfer(newId);
  const held = hold();
  const post = transfer.begin(me, peer, leg, held, target, 0);
  assert.ok(post);
  return { transfer, held, post };
}

function push(post: TransferRequest, name: string, content: Doc) {
  const links = (post.body.callTransfer as Doc).links as Doc;
  return { url: links[name], body: { [name]: content } };
}

const accept = (post: TransferRequest) => push(post, 'transferAcceptance', {});
const complete = (post: TransferRequest, body: Doc) => push(post, 'transferCompletion', body);

test('one private request, acceptance and completion', () => {
  const { transfer, held, post } = start();
  const base = `https://t/callAgent/e/${post.id}/call`;
  assert.equal(post.url, url);
  assert.deepEqual(post.body, { callTransfer: {
    target: { id: target },
    transferor: { details: { id: me.mri, endpointId: 'e', participantId: 'p', languageId: 'en-US' }, authorizationToken: null },
    links: { transferAcceptance: base + '/transferAcceptance/', transferCompletion: base + '/transferCompletion/' },
    transferContext: { customContext: { callDetails: {} } },
  } });
  assert.equal(transfer.begin(me, peer, leg, held, target, 200), null);
  assert.equal(transfer.phase, 'waiting');
  assert.equal(transfer.push(accept(post), 1000), 'calling');
  assert.equal(transfer.push(accept(post), 2000), null);
  assert.equal(transfer.deadlineMs, 61_000);
  assert.equal(transfer.push(complete(post, { code: 0 }), 9000), 'transferred');
  assert.equal(transfer.peerEnded(), null);
  assert.equal(transfer.leave(), null);
  assert.equal(transfer.deadlineMs, null);
  assert.ok(held.silent);
});

test('failures leave the original call held and resumable', () => {
  for (const body of [{ code: 480 }, { code: 409 }, {}, { code: '0' }, { code: null }, { code: false }]) {
    const { transfer, held, post } = start();
    if (body.code === 480) transfer.push(accept(post), 1000);
    assert.equal(transfer.push(complete(post, body), 3000), 'failed');
    assert.equal(held.phase, 'held');
    assert.ok(held.silent);
    assert.ok(held.resume(me));
  }
});

test('no acceptance and no completion have different deadlines', () => {
  const { transfer, held, post } = start();
  assert.equal(transfer.expire(29_999), null);
  assert.equal(transfer.push(accept(post), 30_000), 'failed');
  assert.ok(held.silent);
  const retry = transfer.begin(me, peer, leg, held, target, 31_000)!;
  assert.equal(transfer.push(accept(retry), 32_000), 'calling');
  assert.equal(transfer.expire(91_999), null);
  assert.equal(transfer.expire(92_000), 'unknown');
  assert.equal(transfer.expire(93_000), null);
  assert.equal(transfer.push(complete(retry, { code: 0 }), 94_000), null);
});

test('stale requests and pushes cannot finish a retry or a different call', () => {
  const { transfer, held, post } = start();
  assert.equal(transfer.refused(post.id), 'failed');
  const retry = transfer.begin(me, peer, leg, held, target, 500)!;
  assert.equal(transfer.refused(post.id), null);
  assert.equal(transfer.push(complete(post, { code: 0 }), 1000), null);
  assert.equal(transfer.push(accept(post), 2000), null);
  assert.equal(transfer.push(accept(retry), 3000), 'calling');
  assert.equal(transfer.leave(), 'ended');
  const late = complete(retry, { code: 0 });
  assert.equal(transfer.push(late, 4000), null);
  const other = start().transfer;
  assert.equal(other.push(late, 4000), null);
  assert.equal(other.phase, 'waiting');
});

test('only an accepted transfer survives the peer leaving', () => {
  assert.equal(start().transfer.peerEnded(), 'ended');
  const { transfer, post } = start();
  transfer.push(accept(post), 1000);
  assert.equal(transfer.peerEnded(), 'transferred');
  assert.equal(transfer.peerEnded(), null);
});

test('transfer requires a held pair and a different work account', () => {
  const transfer = new BlindTransfer(newId);
  const held = hold();
  for (const bad of ['8:orgid:ME', peer, '4:+15550111', '28:bot', '', '8:orgid:', '8:orgid:cal/other']) {
    assert.equal(transfer.begin(me, peer, leg, held, bad, 0), null);
  }
  for (const address of [null, 'https://example.org/transfer']) {
    assert.equal(transfer.begin(me, peer, { ...leg, transfer: address }, held, target, 0), null);
  }
  assert.equal(transfer.begin(me, null, leg, held, target, 0), null);
  assert.equal(transfer.begin(me, peer, leg, hold(false), target, 0), null);
  assert.equal(transfer.phase, 'idle');
});
