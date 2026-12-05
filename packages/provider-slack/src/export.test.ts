import assert from 'node:assert/strict';
import { test } from 'node:test';

import { SlackActions } from './actions.ts';
import { SlackClient } from './client.ts';
import { SlackDirectory } from './directory.ts';
import { SlackHistory } from './history.ts';
import { SlackLive } from './live.ts';
import { SlackSaved } from './saved.ts';
import { COOKIE, TOKEN, fakeSlack, message, type SlackAnswer, type SlackCall } from './testing.ts';
import { SlackTranslator } from './translator.ts';

function setup(route: (call: SlackCall) => SlackAnswer | undefined) {
  const server = fakeSlack((call) => route(call) ?? (call.method === 'users.info' ? { body: { ok: true, user: { id: call.args.user, name: 'alice' } } } : undefined));
  const client = new SlackClient(TOKEN, COOKIE, { fetch: server.fetcher });
  const directory = new SlackDirectory(client, 'https://test.slack.com');
  const history = new SlackHistory(client, directory);
  const saved = new SlackSaved(client, history);
  const translator = new SlackTranslator(directory, 'U000');
  const live = new SlackLive({ client, directory, history, myId: 'U000' });
  return { server, actions: new SlackActions({ client, directory, history, live, translator, saved, myId: 'U000' }) };
}

test('the export follows the history cursor and brings every thread reply once', async () => {
  const { actions, server } = setup((call) => {
    if (call.method === 'conversations.history') {
      return call.args.cursor === undefined
        ? { body: { ok: true, messages: [message('1780000003.000000'), message('1780000002.000000', { reply_count: 2, thread_ts: '1780000002.000000' })], has_more: true, response_metadata: { next_cursor: 'c2' } } }
        : { body: { ok: true, messages: [message('1780000001.000000')], has_more: false } };
    }
    if (call.method === 'conversations.replies') {
      return call.args.cursor === undefined
        ? { body: { ok: true, messages: [message('1780000002.000000', { thread_ts: '1780000002.000000' }), message('1780000002.500000', { thread_ts: '1780000002.000000' })], has_more: true, response_metadata: { next_cursor: 'r2' } } }
        : { body: { ok: true, messages: [message('1780000002.000000', { thread_ts: '1780000002.000000' }), message('1780000004.000000', { thread_ts: '1780000002.000000' })], has_more: false } };
    }
    return undefined;
  });
  const first = await actions.historyBefore('C001', 'c', null);
  assert.deepEqual(first.messages.map((m) => [m.id, m.threadId]), [
    ['C001:1780000003.000000', null],
    ['C001:1780000002.000000', null],
    ['C001:1780000002.500000', 'C001:1780000002.000000'],
    ['C001:1780000004.000000', 'C001:1780000002.000000'],
  ]);
  assert.equal(first.next, 'c2');
  const second = await actions.historyBefore('C001', 'c', first.next);
  assert.deepEqual(second.messages.map((m) => m.id), ['C001:1780000001.000000']);
  assert.equal(second.next, null);
  const reads = server.calls.filter((c) => c.method === 'conversations.history');
  assert.deepEqual(reads.map((c) => [c.args.limit, c.args.cursor]), [['200', undefined], ['200', 'c2']]);
});
