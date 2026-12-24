import assert from 'node:assert/strict';
import test from 'node:test';

import type { LocalMessage } from '@rocket-vibe/provider-api/rows';

import { BackgroundNotices, noticeText, READ_BACK, type RoomState } from './backgroundNotices.ts';

const room = (rid: string, over: Partial<RoomState> = {}): RoomState =>
  ({ rid, type: 'd', title: rid, lastMessage: 'preview', lastMessageTs: 10, unread: 0, mentions: 0, alert: false, ...over });
const message = (id: string, over: Partial<LocalMessage> = {}): LocalMessage =>
  ({ id, rid: 'dm', text: id, ts: 20, authorId: 'ann', authorName: 'Ann', systemType: null, editedAt: null, attachments: null, ...over }) as LocalMessage;
const watch = (rooms: RoomState[], options: Partial<ConstructorParameters<typeof BackgroundNotices>[0]> = {}) => {
  const notices = new BackgroundNotices({ me: 'me', read: async () => [], ...options });
  notices.begin(rooms);
  return notices;
};
const unread = { lastMessageTs: 20, unread: 1, alert: true };

test('a direct message is announced once, counted, then withdrawn when read', async () => {
  const notices = watch([room('dm')]);
  const [first] = await notices.look([room('dm', unread)], [message('hello')]);
  assert.ok(first?.kind === 'show');
  assert.deepEqual([first.author, first.message?.text, first.count], ['Ann', 'hello', 1]);
  assert.deepEqual(await notices.look([room('dm', unread)], []), []);
  const [second] = await notices.look([room('dm', { ...unread, lastMessageTs: 30 })], [message('again', { ts: 30 })]);
  assert.ok(second?.kind === 'show');
  assert.equal(second.count, 2);
  assert.deepEqual(await notices.look([room('dm', { lastMessageTs: 30 })], []), [{ kind: 'withdraw', rid: 'dm' }]);
  assert.deepEqual(await notices.look([room('dm', { lastMessageTs: 30 })], []), []);
});

test('a notification from before a restart is withdrawn once its room is read', async () => {
  const notices = watch([room('dm', unread)]);
  assert.deepEqual(await notices.look([room('dm', { lastMessageTs: 20 })], []), [{ kind: 'withdraw', rid: 'dm' }]);
});

test('a channel message is announced only when it names me', async () => {
  const notices = watch([room('c', { type: 'c' })]);
  const heard = [message('x', { rid: 'c' })];
  assert.deepEqual(await notices.look([room('c', { type: 'c', ...unread })], heard), []);
  const named = await notices.look([room('c', { type: 'c', ...unread, lastMessageTs: 30, mentions: 1 })], [message('y', { rid: 'c', ts: 30 })]);
  assert.equal(named.length, 1);
});

test('where the counts do not tell a mention, the message does', async () => {
  const namesMe = (m: LocalMessage) => m.text?.includes('@me') === true;
  const notices = watch([room('c', { type: 'c' })], { namesMe });
  const state = room('c', { type: 'c', ...unread, lastMessageTs: 30 });
  const [notice] = await notices.look([state], [message('hi @me', { rid: 'c' }), message('later', { rid: 'c', ts: 30 })]);
  assert.ok(notice?.kind === 'show');
  assert.equal(notice.message?.text, 'hi @me');
});

test('my own message from another device, an edit and a join announce nothing', async () => {
  const notices = watch([room('dm')]);
  const state = room('dm', unread);
  assert.deepEqual(await notices.look([state], [message('mine', { authorId: 'me' })]), []);
  assert.deepEqual(await notices.look([{ ...state, lastMessageTs: 30 }], [message('edited', { ts: 30, editedAt: 31 })]), []);
  assert.deepEqual(await notices.look([{ ...state, lastMessageTs: 40 }], [message('joined', { ts: 40, systemType: 'uj' })]), []);
});

test('what a gap hid is read back, for a few conversations', async () => {
  const names = Array.from({ length: READ_BACK + 2 }, (_, i) => `dm${i}`);
  const asked: string[] = [];
  const notices = watch(names.map((n) => room(n)), {
    read: async ({ rid }) => { asked.push(rid); return [message('b', { rid, ts: 20 }), message('a', { rid, ts: 15 })]; },
  });
  const found = await notices.look(names.map((n) => room(n, unread)), []);
  assert.equal(asked.length, READ_BACK);
  assert.equal(found.length, names.length);
  assert.ok(found[0]?.kind === 'show' && found.at(-1)?.kind === 'show');
  assert.deepEqual([found[0].count, found[0].message?.text], [2, 'b']);
  const last = found.at(-1);
  assert.ok(last?.kind === 'show');
  assert.deepEqual([last.count, last.message, last.preview], [1, null, 'preview']);
});

test('a first sync announces nothing of what was already there', async () => {
  const notices = watch([]);
  assert.deepEqual(await notices.look([room('dm', unread)], []), []);
  assert.equal((await notices.look([room('dm', { ...unread, lastMessageTs: 30 })], [message('new', { ts: 30 })])).length, 1);
});

test('a notification shows the words, else the file', () => {
  const same = (text: string) => text;
  assert.equal(noticeText(message(' hi '), 'preview', same), 'hi');
  assert.equal(noticeText(message('', { attachments: '[{"title":"plan.pdf"}]' }), null, same), '📎 plan.pdf');
  assert.equal(noticeText(null, 'preview', same), 'preview');
  assert.equal(noticeText(message('', { attachments: 'not json' }), 'preview', same), null);
});
