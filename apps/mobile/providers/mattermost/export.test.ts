import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { Session } from '../../lib/auth.ts';
import { RestClient } from '../../lib/rest.ts';
import { createMattermostProvider } from './index.ts';
import { MM_EXPORT_PAGE } from './history.ts';
import { fakeServer, post, postList, type Call } from './testing.ts';

const session = (base: string): Session => ({ kind: 'mattermost', baseUrl: base, userId: 'me', username: 'me', authToken: 'token', siteUrl: null });

function account(route: (call: Call) => { status?: number; body?: unknown } | undefined) {
  const server = fakeServer((call) => {
    if (call.path === '/users/ids') return { body: [{ id: 'u-bob', username: 'bob' }] };
    return route(call);
  });
  const provider = createMattermostProvider(session(server.base), new RestClient(server.base), () => 'id', { fetch: server.fetcher, listener: {} as never });
  return { server, actions: provider.actions };
}

test('the export pages back by post id, replies included, until the server has nothing older', async () => {
  const full = Array.from({ length: MM_EXPORT_PAGE }, (_, i) => post(`p${i}`, { create_at: 10_000 - i }));
  const { actions, server } = account((call) => {
    if (call.path !== '/channels/ch1/posts') return undefined;
    if (call.query.get('before') === null) return { body: postList(full) };
    return { body: { ...postList([post('r1', { create_at: 50, root_id: 'p0' }), post('gone', { create_at: 40, delete_at: 41 })]), prev_post_id: '' } };
  });
  const first = await actions.historyBefore!('ch1', 'c', null);
  assert.equal(first.messages.length, MM_EXPORT_PAGE);
  assert.equal(first.next, `p${MM_EXPORT_PAGE - 1}`);
  const second = await actions.historyBefore!('ch1', 'c', first.next);
  assert.deepEqual(second.messages.map((m) => [m.id, m.threadId]), [['r1', 'p0']]);
  assert.equal(second.next, null);
  const asked = server.calls.filter((c) => c.path === '/channels/ch1/posts');
  assert.deepEqual(asked.map((c) => [c.query.get('per_page'), c.query.get('collapsedThreads'), c.query.get('before')]), [
    [String(MM_EXPORT_PAGE), 'false', null],
    [String(MM_EXPORT_PAGE), 'false', `p${MM_EXPORT_PAGE - 1}`],
  ]);
});

test('a refusal reaches the reader with its status', async () => {
  const { actions } = account((call) => (call.path === '/channels/ch1/posts' ? { status: 403, body: { id: 'api.context.permissions.app_error', message: 'no' } } : undefined));
  await assert.rejects(actions.historyBefore!('ch1', 'c', null), (e: unknown) => (e as { status?: number }).status === 403);
});
