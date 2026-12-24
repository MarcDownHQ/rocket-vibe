import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fakeServer } from './testing.ts';
import { mattermostUnread } from './auth.ts';
import type { Session } from '../../lib/auth.ts';

const session = (base: string): Session => ({ kind: 'mattermost', baseUrl: base, userId: 'me', username: 'me', authToken: 'token', siteUrl: null });

function account(type: string, unread: number) {
  return fakeServer((call) => {
    if (call.path === '/users/me/channels') return { body: [{ id: 'c1', type, total_msg_count_root: 10 }] };
    if (call.path === '/users/me/channel_members') return { body: [{ channel_id: 'c1', msg_count_root: 10 - unread, mention_count: 0 }] };
    return undefined;
  });
}

test('an unread direct or group conversation of a closed account asks for attention, a channel only shows unread', async () => {
  for (const [type, unread, expected] of [['O', 0, 'none'], ['O', 2, 'unread'], ['D', 1, 'attention'], ['G', 1, 'attention']] as const) {
    const server = account(type, unread);
    assert.equal(await mattermostUnread(session(server.base), { fetch: server.fetcher }), expected, type);
  }
});

test('a reply in a closed account is unread when it does not collapse threads', async () => {
  for (const [value, expected] of [['on', 'none'], ['off', 'unread']] as const) {
    const server = fakeServer((call) => {
      if (call.path === '/users/me/channels') return { body: [{ id: 'c1', type: 'O', total_msg_count: 12, total_msg_count_root: 10 }] };
      if (call.path === '/users/me/channel_members') return { body: [{ channel_id: 'c1', msg_count: 11, msg_count_root: 10, mention_count: 0 }] };
      if (call.path === '/config/client') return { body: { CollapsedThreads: 'default_on' } };
      if (call.path === '/users/me/preferences/display_settings/name/collapsed_reply_threads') return { body: { value } };
      return undefined;
    });
    assert.equal(await mattermostUnread(session(server.base), { fetch: server.fetcher }), expected, value);
  }
});
