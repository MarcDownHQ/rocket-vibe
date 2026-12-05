import assert from 'node:assert/strict';
import { test } from 'node:test';

import { ActionsRC } from './actions.ts';
import { FILE_PAGE, filesRoute, rcFileOffset, rcFilePage } from './files.ts';
import type { RestClient } from '../../lib/rest.ts';

const image = {
  _id: 'f1',
  name: 'stripes.jpg',
  size: 358225,
  type: 'image/jpeg',
  typeGroup: 'image',
  uploadedAt: '2026-09-24T17:46:46.829Z',
  user: { _id: 'u1', username: 'alice', name: 'Alice Martin' },
  path: '/file-upload/f1/stripes.jpg',
  url: 'http://bench/file-upload/f1/stripes.jpg',
  complete: true,
  uploading: false,
};

test('a listed file maps to a room file, with its kind from typeGroup and its path for the file layer', () => {
  const page = rcFilePage({ files: [image, { ...image, _id: 'f2', name: 'report.pdf', type: 'application/pdf', typeGroup: 'application', user: { username: 'bob' } }], total: 2 }, 0);
  assert.deepEqual(page.files[0], {
    id: 'f1',
    messageId: null,
    name: 'stripes.jpg',
    mime: 'image/jpeg',
    kind: 'image',
    size: 358225,
    ts: Date.parse('2026-09-24T17:46:46.829Z'),
    author: 'Alice Martin',
    source: { path: '/file-upload/f1/stripes.jpg', thumbnail: null, encryption: null },
  });
  assert.equal(page.files[1]?.kind, 'file');
  assert.equal(page.files[1]?.author, 'bob');
  assert.equal(page.next, null);
});

test('an unfinished upload or a file without id is left out, a missing path is rebuilt', () => {
  const page = rcFilePage({ files: [{ ...image, complete: false }, { name: 'x' }, { ...image, _id: 'f3', path: undefined, name: 'a b.png' }], total: 3 }, 0);
  assert.deepEqual(page.files.map((f) => f.source.path), ['/file-upload/f3/a%20b.png']);
});

test('the cursor is the offset of the next page until the total is reached', () => {
  const full = Array.from({ length: FILE_PAGE }, (_, i) => ({ ...image, _id: `f${i}` }));
  assert.equal(rcFilePage({ files: full, total: 120 }, 0).next, String(FILE_PAGE));
  assert.equal(rcFilePage({ files: full, total: 100 }, 50).next, null);
  assert.equal(rcFilePage({ files: [], total: 120 }, 100).next, null);
  assert.equal(rcFilePage({ files: full }, 0).next, String(FILE_PAGE));
  assert.equal(rcFileOffset(null), 0);
  assert.equal(rcFileOffset('50'), 50);
  assert.equal(rcFileOffset('nope'), 0);
});

test('the route follows the room type, read once per room', async () => {
  assert.equal(filesRoute('c'), 'channels.files');
  assert.equal(filesRoute('p'), 'groups.files');
  assert.equal(filesRoute('d'), 'im.files');
  const calls: { path: string; params: unknown }[] = [];
  const client = {
    get: async (path: string, options: { params?: unknown }) => {
      calls.push({ path, params: options.params });
      if (path === 'rooms.info') return { room: { _id: 'r1', t: 'p', name: 'secret' } };
      return { files: [image], total: 1 };
    },
  } as unknown as RestClient;
  const actions = new ActionsRC(client);
  await actions.roomFiles('r1', null);
  await actions.roomFiles('r1', '50');
  assert.deepEqual(calls.map((c) => c.path), ['rooms.info', 'groups.files', 'groups.files']);
  assert.deepEqual(calls[2]?.params, { roomId: 'r1', count: FILE_PAGE, offset: 50, sort: '{"uploadedAt":-1}' });
});
