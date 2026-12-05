import assert from 'node:assert/strict';
import { test } from 'node:test';

import { appendFiles, attachmentFile, bareMime, fileKind, isMedia, localRoomFiles, type StoredFileMessage } from './roomFiles.ts';

const row = (id: string, ts: number, attachments: unknown[] | null, over: Partial<StoredFileMessage> = {}): StoredFileMessage => ({
  id,
  ts,
  authorName: 'alice',
  systemType: null,
  attachments: attachments === null ? null : JSON.stringify(attachments),
  ...over,
});

test('the kind comes from the MIME family, its parameters dropped', () => {
  assert.equal(fileKind('image/png'), 'image');
  assert.equal(fileKind('video/mp4'), 'video');
  assert.equal(fileKind('audio/ogg'), 'audio');
  assert.equal(fileKind('application/pdf'), 'file');
  assert.equal(fileKind(''), 'file');
  assert.equal(bareMime('Text/Plain; charset=utf-8'), 'text/plain');
  assert.equal(bareMime(undefined), '');
});

test('a Rocket.Chat image keeps its original as the path and its thumbnail for the grid', () => {
  const file = attachmentFile(
    { type: 'file', title: 'shot.png', title_link: '/file-upload/f1/shot.png', image_url: '/file-upload/t1/shot.png', image_type: 'image/png', image_size: 1200 },
    { id: 'm1', ts: 5, author: 'alice' },
  );
  assert.deepEqual(file, {
    id: '/file-upload/f1/shot.png',
    messageId: 'm1',
    name: 'shot.png',
    mime: 'image/png',
    kind: 'image',
    size: 1200,
    ts: 5,
    author: 'alice',
    source: { path: '/file-upload/f1/shot.png', thumbnail: '/file-upload/t1/shot.png', encryption: null },
  });
});

test('a WhatsApp video, a Vibez file id and an encrypted file are carried as the timeline stores them', () => {
  const video = attachmentFile({ type: 'file', title: 'clip', title_link: 'wa-file:1', video_url: 'wa-file:1', video_type: 'video/mp4', video_size: 9, size: 9 }, { id: 'm', ts: 1, author: '' });
  assert.equal(video?.kind, 'video');
  assert.equal(video?.source.thumbnail, null);
  const vibez = attachmentFile({ type: 'file', fileId: 'abc', title: 'a.pdf', title_link: '/api/v1/files/abc', size: 3 }, { id: 'm', ts: 1, author: '' });
  assert.equal(vibez?.id, 'abc');
  assert.equal(vibez?.kind, 'file');
  const encryption = { key: { k: 'secret' }, iv: 'iv' };
  assert.deepEqual(attachmentFile({ type: 'file', title_link: '/file-upload/x/enc.bin', encryption }, { id: 'm', ts: 1, author: '' })?.source.encryption, encryption);
  assert.equal(attachmentFile({ type: 'file', title_link: '/file-upload/x/a%20b.txt' }, { id: 'm', ts: 1, author: '' })?.name, 'a b.txt');
});

test('quotes, cards, link previews and social posts are not files', () => {
  const m = { id: 'm', ts: 1, author: '' };
  assert.equal(attachmentFile({ message_link: 'https://x/m', image_url: '/i.png' }, m), null);
  assert.equal(attachmentFile({ native_card: true, title_link: 'https://example.com' }, m), null);
  assert.equal(attachmentFile({ native_social: {} }, m), null);
  assert.equal(attachmentFile({ permalink_preview: true, image_url: '/i.png' }, m), null);
  assert.equal(attachmentFile({ title: 'Build', title_link: 'https://ci.example/1' }, m), null);
  assert.notEqual(attachmentFile({ image_url: 'https://teams/img' }, m), null);
});

test('the stored messages give their files newest first, once each, system messages skipped', () => {
  const image = { type: 'file', title: 'a.png', title_link: '/f/a', image_url: '/f/a', image_type: 'image/png' };
  const files = localRoomFiles([
    row('old', 1, [image]),
    row('new', 3, [{ type: 'file', title: 'b.pdf', title_link: '/f/b' }, { message_link: 'x' }], { authorAlias: 'Bot' }),
    row('sys', 4, [{ type: 'file', title_link: '/f/c' }], { systemType: 'rm' }),
    row('none', 5, null),
    row('broken', 6, null, { attachments: '{not json' }),
    row('again', 2, [image]),
  ]);
  assert.deepEqual(files.map((f) => [f.id, f.messageId, f.author]), [['/f/b', 'new', 'Bot'], ['/f/a', 'again', 'alice']]);
  assert.deepEqual(files.filter(isMedia).map((f) => f.id), ['/f/a']);
});

test('a page adds only files not listed yet, and says how many', () => {
  const [a, b] = localRoomFiles([row('1', 2, [{ type: 'file', title_link: '/a' }]), row('2', 1, [{ type: 'file', title_link: '/b' }])]);
  const first = appendFiles([], [a!]);
  assert.equal(first.added, 1);
  const second = appendFiles(first.files, [a!, b!, b!]);
  assert.deepEqual(second.files.map((f) => f.id), ['/a', '/b']);
  assert.equal(second.added, 1);
  assert.equal(appendFiles(second.files, [a!]).added, 0);
});
