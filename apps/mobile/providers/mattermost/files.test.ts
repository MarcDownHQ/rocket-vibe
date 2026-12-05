import assert from 'node:assert/strict';
import { test } from 'node:test';

import { ROOM_FILES_UNAVAILABLE } from '../../lib/provider.ts';
import { MmClient } from './client.ts';
import { MmDirectory } from './directory.ts';
import { MM_FILE_PAGE, MmRoomFiles, mmFilePage, mmFilePageIndex } from './files.ts';
import { fakeServer } from './testing.ts';

const info = (id: string, over: Record<string, unknown> = {}) => ({
  id,
  user_id: 'u-bob',
  post_id: `p-${id}`,
  channel_id: 'dm',
  create_at: 1796490529171,
  update_at: 1796490529171,
  delete_at: 0,
  name: `${id}.png`,
  extension: 'png',
  size: 8,
  mime_type: 'image/png',
  mini_preview: null,
  ...over,
});

const answer = (infos: ReturnType<typeof info>[]) => ({
  order: infos.map((i) => i.id),
  file_infos: Object.fromEntries(infos.map((i) => [i.id, i])),
  next_file_info_id: '',
  prev_file_info_id: '',
});

test('a searched file maps to a room file with its post, a thumbnail for an image that has one, and a bare MIME', () => {
  const page = mmFilePage(answer([info('a', { has_preview_image: true }), info('b', { name: 'note.txt', mime_type: 'text/plain; charset=utf-8' }), info('c')]), 'dm', 0, (id) => (id === 'u-bob' ? 'Bob' : ''));
  assert.equal(page.files[2]?.source.thumbnail, null);
  assert.deepEqual(page.files[0], {
    id: 'a',
    messageId: 'p-a',
    name: 'a.png',
    mime: 'image/png',
    kind: 'image',
    size: 8,
    ts: 1796490529171,
    author: 'Bob',
    source: { path: '/api/v4/files/a', thumbnail: '/api/v4/files/a/thumbnail', encryption: null },
  });
  assert.equal(page.files[1]?.mime, 'text/plain');
  assert.equal(page.files[1]?.kind, 'file');
  assert.equal(page.files[1]?.source.thumbnail, null);
  assert.equal(page.next, '1');
});

test('another channel’s or a deleted file is left out, an empty page ends the list', () => {
  const page = mmFilePage(answer([info('a', { channel_id: 'other' }), info('b', { delete_at: 5 }), info('c')]), 'dm', 2, () => '');
  assert.deepEqual(page.files.map((f) => f.id), ['c']);
  assert.equal(page.next, '3');
  assert.equal(mmFilePage(answer([]), 'dm', 3, () => '').next, null);
  assert.equal(mmFilePageIndex(null), 0);
  assert.equal(mmFilePageIndex('2'), 2);
  assert.equal(mmFilePageIndex('-1'), 0);
});

test('the search is scoped by the channel name in its team, the scope read once', async () => {
  const server = fakeServer((call) => {
    if (call.path === '/channels/dm') return { body: { id: 'dm', type: 'D', name: 'me__u-bob', team_id: '' } };
    if (call.path === '/users/me/teams') return { body: [{ id: 'team' }] };
    if (call.path === '/teams/team/files/search') return { body: (call.body as { page: number }).page === 0 ? answer([info('a')]) : answer([]) };
    if (call.path === '/users/ids') return { body: [{ id: 'u-bob', username: 'bob' }] };
    return undefined;
  });
  const client = new MmClient(server.base, 'token', { fetch: server.fetcher });
  const files = new MmRoomFiles(client, new MmDirectory(client));
  const first = await files.page('dm', null);
  assert.equal(first.files[0]?.author, 'bob');
  const second = await files.page('dm', first.next);
  assert.deepEqual(second, { files: [], next: null });
  const searches = server.calls.filter((c) => c.path.endsWith('/files/search'));
  assert.deepEqual(searches.map((c) => c.body), [
    { terms: 'in:me__u-bob', is_or_search: false, page: 0, per_page: MM_FILE_PAGE },
    { terms: 'in:me__u-bob', is_or_search: false, page: 1, per_page: MM_FILE_PAGE },
  ]);
  assert.equal(server.calls.filter((c) => c.path === '/channels/dm').length, 1);
});

test('file search turned off on the server says so rather than failing', async () => {
  const server = fakeServer((call) => {
    if (call.path === '/channels/c') return { body: { id: 'c', type: 'O', name: 'town-square', team_id: 'team' } };
    if (call.path === '/teams/team/files/search') return { status: 501, body: { id: 'api.post.search_files.disabled.app_error', message: 'disabled' } };
    return undefined;
  });
  const client = new MmClient(server.base, 'token', { fetch: server.fetcher });
  await assert.rejects(new MmRoomFiles(client, new MmDirectory(client)).page('c', null), new RegExp(ROOM_FILES_UNAVAILABLE));
});
