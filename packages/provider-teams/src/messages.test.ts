import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import type { SyncEngine } from '@rocket-vibe/provider-api/sync';
import type { TeamsClient } from './client.ts';
import { TeamsRooms, TeamsSync, TeamsThreads } from './sync.ts';
import { TeamsDirectory, toMessage, unknownPeople } from './translate.ts';

type Doc = Record<string, unknown>;
type Case = { chat?: string; raw: Doc; shows: Doc | null };

/** Chat service messages by what they are, each with what its row shows (null
 *  for none), read by both halves of the provider. */
const CORPUS = JSON.parse(readFileSync(new URL('../../../crates/rv-teams/tests/messages.json', import.meta.url), 'utf8')) as Record<string, Case[]>;
const CHAT = '19:chat@thread.v2';

function people(): TeamsDirectory {
  const directory = new TeamsDirectory();
  directory.remember('8:orgid:ada', 'Ada');
  directory.remember('8:orgid:bob', 'Bob');
  return directory;
}

const sent = (raw: Doc): Doc => ({
  id: '1794045600500', from: 'https://x/v1/users/ME/contacts/8:orgid:bob', originalarrivaltime: '2026-11-07T10:00:00.5000000Z', ...raw,
});

for (const [group, cases] of Object.entries(CORPUS)) {
  test(`${group}: each shows what the corpus says`, () => {
    assert.ok(cases.length > 0);
    for (const { chat, raw, shows } of cases) {
      const m = toMessage(chat ?? CHAT, sent(raw), people());
      const found = m && { text: m.text, event: m.systemType, attachments: m.attachments === null ? null : JSON.parse(m.attachments) as unknown, author: m.authorId };
      assert.deepEqual(found, shows && { event: null, attachments: null, author: '8:orgid:bob', ...shows }, JSON.stringify(raw));
    }
  });
}

test('the people a message quotes or forwards are looked up', () => {
  const rows = [...CORPUS['quoted authors']!, ...CORPUS.forwards!].map((c) => sent(c.raw));
  assert.deepEqual(unknownPeople(rows, new TeamsDirectory(), '8:orgid:bob'), ['8:orgid:unknown', '8:orgid:ada']);
});

test('an id is never learned as a name', () => {
  const directory = people();
  directory.remember('8:orgid:ada', 'orgid:ada');
  directory.remember('8:orgid:ada', '8:orgid:ADA');
  assert.equal(directory.name('8:orgid:ada'), 'Ada');
  directory.remember('8:orgid:ada', 'Ada: on leave');
  assert.equal(directory.name('8:orgid:ada'), 'Ada: on leave');
});

test("an object named by Skype's host is asked of the account's own gateway", () => {
  const directory = people();
  directory.ams = 'https://eu-prod.asyncgw.teams.microsoft.com/';
  const raw = sent({ messagetype: 'RichText/Html', content: '<p><img src="https://eu-api.asm.skype.com/v1/objects/0-weu/views/imgo"></p>' });
  const url = () => (JSON.parse(toMessage(CHAT, raw, directory)?.attachments ?? '[]') as Doc[])[0]?.image_url;
  assert.equal(url(), 'https://eu-prod.asyncgw.teams.microsoft.com/v1/objects/0-weu/views/imgo');
  directory.ams = null;
  assert.equal(url(), 'https://eu-api.asm.skype.com/v1/objects/0-weu/views/imgo');
});

const call = (id: string, content: string, extra: Doc = {}): Doc => ({
  id, messagetype: 'Event/Call', from: '8:orgid:ada', originalarrivaltime: '2026-11-07T10:30:00Z', content, ...extra,
});
const STARTED = call('1794045600000', '<callEventType>callStarted</callEventType><callId>c-1</callId><partlist/>');
const ENDED = call('1794047400000', '<ended/><callId>c-1</callId><partlist><part><duration>61.4</duration></part><part><duration>12</duration></part></partlist>');

test("a chat call's end replaces its running card", () => {
  const directory = people();
  const started = toMessage(CHAT, STARTED, directory);
  assert.deepEqual([started?.systemType, started?.callId], ['videoconf', `${CHAT}/1794045600000`]);
  const ended = toMessage(CHAT, ENDED, directory);
  assert.deepEqual([ended?.id, ended?.ts, ended?.systemType, ended?.text, ended?.callId], [started?.id, 1794045600000, 'videoconf-ended', '61', null]);
});

test('a page ties a call to its end in any order', () => {
  const directory = people();
  directory.learnCalls([ENDED, STARTED]);
  assert.equal(toMessage(CHAT, ENDED, directory)?.id, `${CHAT}/1794045600000`);

  const earlier = people();
  toMessage(CHAT, ENDED, earlier);
  const start = toMessage(CHAT, STARTED, earlier);
  assert.deepEqual([start?.systemType, start?.text, start?.callId], ['videoconf-ended', '61', null]);
});

test('an end read after a restart finds the running card the store holds', async () => {
  const directory = people();
  const sync = new TeamsSync({} as TeamsClient, new TeamsRooms(), new TeamsThreads(), directory, '8:orgid:bob');
  const asked: [string, number][] = [];
  const store = { runningCall: async (rid: string, at: number) => { asked.push([rid, at]); return `${CHAT}/1794045600000`; } } as unknown as SyncEngine['syncStore'];
  await sync.learnCalls(CHAT, [ENDED], store);
  assert.deepEqual(asked, [[CHAT, 1794047400000]]);
  assert.equal(toMessage(CHAT, ENDED, directory)?.id, `${CHAT}/1794045600000`);

  await sync.learnCalls(CHAT, [ENDED, call('1794047500000', '<ended/><callId>c-2</callId>', { parentMessageId: '1794045500000' })], store);
  assert.equal(asked.length, 1, 'a start already known and a reply on its start ask nothing');
});

test('the older call form is read too', () => {
  const kind = (content: string) => toMessage(CHAT, call('1794045600000', content), people())?.systemType;
  assert.equal(kind('<partlist type="started" alt=""></partlist>'), 'videoconf');
  assert.equal(kind('<partlist type="ended"><part><duration>5</duration></part></partlist>'), 'videoconf-ended');
  assert.equal(kind('<partlist type="missed"></partlist>'), 'videoconf-ended');
  assert.equal(kind('<partlist></partlist>'), undefined);
});
