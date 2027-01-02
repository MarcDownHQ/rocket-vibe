import assert from 'node:assert/strict';
import { test } from 'node:test';

import { callPushEvent, legLinksOf, NO_LINKS, takeLinks } from './calling.ts';
import { LocalHold } from './hold.ts';

const me = { mri: '8:orgid:me', name: 'Me', endpoint: 'ep', participant: 'p', surl: 'https://t/', random: 'r' };
const base = 'https://cc.skype.com';
const links = { callLeg: base + '/leg', hold: base + '/hold', transfer: base + '/transfer' };
const leg = legLinksOf({ callAcceptanceAcknowledgement: { links } });
const resume = base + '/resume';
const accepted = { ok: { holdResponse: { links: { resume } } } };

function start(call: LocalHold) {
  const id = call.begin(true, leg);
  assert.ok(id !== null);
  const post = call.prepared(id, true, me, leg);
  assert.ok(post);
  return post;
}

test('placed and answered calls take independent control addresses across a move', () => {
  const event = callPushEvent({ body: { callAcceptance: { links } } });
  assert.ok(event.kind === 'accepted');
  assert.deepEqual(event.links, leg);
  assert.equal(leg.transfer, links.transfer);
  const moved = callPushEvent({ body: {
    mediaAcknowledgement: { links: { transfer: base + '/b/transfer' } },
    links: { callLeg: null, hold: null, resume },
  } });
  assert.ok(moved.kind === 'relinked');
  const current = takeLinks(leg, moved.links);
  assert.deepEqual(current, { ...leg, transfer: base + '/b/transfer' });
  assert.deepEqual(takeLinks(current, legLinksOf({ links: { hold: 'https://example.org/h', transfer: 'http://cc.skype.com/t' } })), current);
  const call = new LocalHold();
  assert.equal(call.begin(false, current), null);
  assert.equal(call.begin(true, NO_LINKS), null);
  assert.equal(call.silent, false);
  const id = call.begin(true, current)!;
  assert.equal(call.prepared(id, false, me, current), null);
  assert.equal(call.phase, 'holdFailed');
});

test('hold waits for media, uses the latest leg and advances on replies alone', () => {
  const call = new LocalHold();
  const id = call.begin(true, leg)!;
  assert.equal(call.phase, 'preparing');
  assert.equal(call.silent, true);
  assert.equal(call.begin(true, leg), null);
  const current = takeLinks(leg, legLinksOf({ links: { hold: base + '/b/hold' } }));
  assert.deepEqual(call.prepared(id, true, me, current), {
    id, url: base + '/b/hold', body: { hold: { holdType: 'musicOnHold', links: { holdCompletion: 'https://t/callAgent/ep/r/call/holdCompletion/' } } },
  });
  assert.equal(call.prepared(id, true, me, leg), null);
  assert.equal(call.phase, 'holding');
  assert.equal(call.reply(id, accepted, me), null);
  assert.equal(call.phase, 'held');
  const post = call.resume(me)!;
  assert.deepEqual(post, {
    id: post.id, url: resume, body: { resume: { links: { resumeCompletion: 'https://t/callAgent/ep/r/call/resumeCompletion/' } } },
  });
  assert.equal(call.phase, 'resuming');
  assert.equal(call.silent, true);
  call.reply(post.id, { ok: {} }, me);
  assert.equal(call.phase, 'live');
  assert.equal(call.silent, false);
  for (const key of ['holdCompletion', 'resumeCompletion']) {
    assert.equal(callPushEvent({ url: 'https://t/callAgent/ep/r/call/' + key + '/', body: { [key]: { code: 0 } } }).kind, 'other');
  }
  assert.equal(call.prepared(call.begin(true, current)!, true, me, current)?.url, current.hold);
});

test('one queued resume, retry at the saved address, stale replies ignored', () => {
  const call = new LocalHold();
  const id = call.begin(true, leg)!;
  assert.equal(call.resume(me), null);
  call.prepared(id, true, me, leg);
  assert.equal(call.resume(me), null);
  const first = call.reply(id, accepted, me)!;
  assert.equal(first.url, resume);
  assert.equal(call.resume(me), null);
  assert.equal(call.reply(id, { error: 410 }, me), null);
  call.reply(first.id, { error: 0 }, me);
  call.backToCall();
  assert.equal(call.phase, 'resumeFailed');
  assert.equal(call.silent, true);
  const retry = call.resume(me)!;
  assert.equal(retry.url, resume);
  call.reply(first.id, { ok: {} }, me);
  assert.equal(call.silent, true);
  call.reply(retry.id, { ok: {} }, me);
  assert.equal(call.silent, false);
});

test('refused or unusable hold stays silent until back or a successful retry and resume', () => {
  for (const result of [{ error: 500 }, { ok: { links: { resume } } }, { ok: { holdResponse: { links: { resume: 'https://cc.skype.com.example.org/r' } } } }]) {
    const call = new LocalHold();
    const post = start(call);
    call.resume(me);
    assert.equal(call.reply(post.id, result, me), null);
    assert.equal(call.phase, 'holdFailed');
    assert.equal(call.silent, true);
    assert.equal(call.resume(me), null);
    const retry = start(call);
    assert.equal(call.reply(retry.id, accepted, me), null);
    assert.equal(call.phase, 'held');
  }
  const call = new LocalHold();
  call.reply(start(call).id, { ok: {} }, me);
  call.backToCall();
  assert.equal(call.silent, false);
});

test('a gone leg or a local hang-up prevents late replies from reopening media', () => {
  for (const error of [404, 410, null]) {
    for (const resuming of [false, true]) {
      const call = new LocalHold();
      let post = start(call);
      if (resuming) {
        call.reply(post.id, accepted, me);
        post = call.resume(me)!;
      }
      if (error === null) call.end();
      else call.reply(post.id, { error }, me);
      call.reply(post.id, accepted, me);
      assert.equal(call.phase, 'ended');
      assert.equal(call.silent, true);
      assert.equal(call.begin(true, leg), null);
      assert.equal(call.resume(me), null);
    }
  }
});
