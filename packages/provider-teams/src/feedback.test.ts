import assert from 'node:assert/strict';
import { test } from 'node:test';

import { meetingLink } from './calls.ts';
import { Routing } from './datachannel.ts';
import { followNotes } from './notes.ts';
import { composeMessage, toHtml } from './compose.ts';
import { presenceRows } from './presence.ts';
import { accountActivity } from './threads.ts';
import { convert, listedChat, fileAttachments, mentionsOf, replyQuote, TeamsDirectory } from './translate.ts';

const chat = '19:chat@thread.v2';
const person = '8:orgid:abc';

test('Activity keeps chat reactions, tag mentions and channel replies distinct from the thread inbox', () => {
  const source = { sourceThreadId: chat, sourceMessageId: '23', sourceReplyChainId: '11',
    sourceUserId: person, activityTimestamp: 123, messagePreview: '<b>ok</b>' };
  const rows = accountActivity({ messages: [
    { properties: { activity: JSON.stringify({ ...source, activityType: 'reactionInChat', activitySubtype: 'like' }), isread: 'false' } },
    { properties: { activity: { ...source, activityType: 'mentionInChat', activitySubtype: 'tag' }, isread: true } },
    { properties: { activity: { ...source, activityType: 'replyToReply', sourceThreadId: '19:channel@thread.tacv2' } } },
    { properties: { activity: '{' } },
    { properties: { activity: { ...source, activityType: 'reaction', sourceMessageId: '../../wrong' } } },
  ] });
  assert.deepEqual(rows.map(row => [row.kind, row.threadId, row.unread, row.tag]), [
    ['reaction', null, true, false], ['mention', null, false, true], ['reply', '19:channel@thread.tacv2/11', true, false],
  ]);
  assert.equal(rows[0].id, chat + '/23');
  assert.equal(rows[0].ts, 123);
  assert.equal(rows[0].text, '**ok**');
  assert.ok(rows[0].emoji);
});

test('native mentions keep names, adjacent prose and addresses separate', () => {
  const directory = new TeamsDirectory();
  directory.remember(person, 'Ada Lovelace');
  const sent = composeMessage('Hi @Ada Lovelace! @abc example@abc.test `@abc`', directory);
  assert.deepEqual(mentionsOf(sent).map(m => m.mri), [person, person, person, person]);
  assert.match(sent.content, /example@abc.test/);
  const html = '<span itemtype="http://schema.skype.com/Mention" itemid="0">Ada Lovelace</span>désolé';
  assert.equal(convert(html, mentionsOf(sent)).text, '@abc désolé');
  directory.remember('8:orgid:second', 'Ada Lovelace');
  assert.equal(composeMessage('@Ada Lovelace', directory).properties, undefined);
  for (const mail of ['fusion_2026_clients@example.org', '_fusion_2026_clients_@example.org', 'fusion__2026__clients@example.org']) {
    assert.equal(toHtml(mail), '<p>' + mail + '</p>');
  }
  const long = 'a'.repeat(800) + 'fin';
  assert.ok(replyQuote({ id: '123', content: long }, directory)?.includes(long));
});

test('reduced and original pastes render separate images without file headers', () => {
  const files = ['pasted-image-a.png', 'pasted-image-b.jpg'].map(title => ({
    title, fileInfo: { fileUrl: 'https://contoso.sharepoint.com/sites/x/' + title },
  }));
  assert.deepEqual(JSON.parse(fileAttachments({ properties: { files: JSON.stringify(files) } }) ?? '[]'),
    files.map(f => ({ image_url: f.fileInfo.fileUrl })));
});

test('empty meetings accept validated links and keep the join context for an unavailable roster', () => {
  const guid = 'a5a24622-abbc-483b-b13c-5f0cf0fe735c';
  const thread = '19:meeting_YWJj==@thread.v2';
  assert.equal(listedChat({ id: thread })?.chatType, 'meeting');
  assert.equal(listedChat({ id: chat }), null);
  const url = 'https://teams.microsoft.com/l/meetup-join/' + encodeURIComponent(thread) + '/0?context=';
  assert.deepEqual(meetingLink(url + encodeURIComponent(JSON.stringify({ Tid: guid, Oid: guid }))),
    { thread, invitation: { thread, tenant: guid, organizer: guid, message: '0' } });
  assert.equal(meetingLink(url + '{}')?.invitation, null);
  assert.equal(meetingLink(url.replace('.com/', '.com.example.org/') + '{}'), null);
  assert.equal(meetingLink(url.replace('meeting_', 'topic_') + '{}'), null);
});

test('a missing report cannot override known presence and an explicit offline still applies', () => {
  assert.deepEqual(presenceRows([{ mri: person }, { mri: person, presence: { availability: 'PresenceUnknown' } },
    { mri: person, presence: { availability: 'Offline' } }]), [{ user: { id: person }, status: 'offline' }]);
});

test('a reused stream id changes owner and a stopped share leaves the stage', () => {
  const route = new Routing();
  const slots = [{ streamId: 7, stream: 'share', label: 'screen' as const, mid: '2' }];
  const source = { id: 21, screen: true, live: true };
  route.plan(slots, new Map([['a', [source]]]));
  route.plan(slots, new Map([['b', [source]]]));
  assert.equal(route.shown(slots)[0].member, 'b');
  route.plan(slots, new Map([['b', [{ ...source, live: false }]]]));
  assert.deepEqual(route.shown(slots), []);
});

test('live notes keep cursor signals transient, ignore echoes and close the socket', async () => {
  let closed = false, changes = 0;
  let peers: { name: string; offset: number }[] = [];
  const sent: string[] = [];
  const socket = {
    send(data: string) { sent.push(data); }, close() { closed = true; }, onopen: null, onclose: null, onerror: null,
    onmessage: (_e: { data: unknown }) => {},
  };
  const follow = followNotes(async () => [{ deltaStreamSocketUrl: 'https://example.org/', id: 'doc', tenantId: 'tenant' }, 'push'],
    'Ada', () => changes++, list => { peers = list; }, () => socket);
  const emit = (...args: unknown[]) => socket.onmessage({ data: '42/fluid,' + JSON.stringify(args) });
  try {
    await Promise.resolve();
    emit('connect_document_success', { clientId: 'me', supportedFeatures: { submit_signals_v2: true } });
    follow.cursor(4);
    await new Promise(resolve => setTimeout(resolve, 245));
    const signal = JSON.parse(sent[0].slice('42/fluid,'.length));
    assert.equal(signal[0], 'submitSignal');
    const body = signal[2][0];
    emit('signal', 'doc', [{ ...body, clientId: 'me' }, { ...body, clientId: 'other' }]);
    assert.deepEqual(peers, [{ name: 'Ada', offset: 4 }]);
    assert.equal(changes, 0);
    emit('op', 'doc', [{ type: 'op', sequenceNumber: 9 }]);
    emit('op', 'doc', [{ type: 'op', sequenceNumber: 9 }]);
    assert.equal(changes, 1);
  } finally { follow.close(); }
  assert.ok(closed);
});

test('plain URLs become anchors outside code and existing links', () => {
  const url = 'https://example.org/jira/browse/IN-5765';
  assert.equal(toHtml(url), '<p><a href="' + url + '">' + url + '</a></p>');
  const input = 'Voir (https://example.org/a_(b)?x=1&y=_ok_). http://x.org! `https://code.org` [docs](https://site.org)';
  const escaped = 'https://example.org/a_(b)?x=1&amp;y=_ok_';
  assert.equal(toHtml(input), '<p>Voir (<a href="' + escaped + '">' + escaped + '</a>). <a href="http://x.org">http://x.org</a>! <code>https://code.org</code> <a href="https://site.org">docs</a></p>');
});
