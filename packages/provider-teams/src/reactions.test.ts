import assert from 'node:assert/strict';
import { test } from 'node:test';
import { unicodeOfShortcode } from '@rocket-vibe/provider-api/emojis';
import type { TeamsClient } from './client.ts';
import { TeamsError } from './auth.ts';
import { TeamsMessageActions } from './outbox.ts';
import { reactionChange, reactionCode, reactionKey, TeamsDirectory, toMessage, unknownPeople } from './translate.ts';

type Emotions = [string, string[]][];
const ME = '8:orgid:me', ADA = '8:orgid:ada', BOB = '8:orgid:bob';
const RID = '19:c@thread.v2';

const raw = (emotions: Emotions) => ({
  id: '1792540521726', messagetype: 'RichText/Html', content: '<p>hi</p>', from: `https://x/v1/users/ME/contacts/${ADA}`,
  originalarrivaltime: '2026-10-20T14:35:21.726Z',
  properties: { emotions: JSON.stringify(emotions.map(([key, users]) => ({ key, users: users.map((mri) => ({ mri })) }))) },
});

function shown(emotions: Emotions): Record<string, { usernames: string[] }> | null {
  const directory = new TeamsDirectory();
  for (const [mri, name] of [[ME, 'Me'], [ADA, 'Sam'], [BOB, 'Sam']] as const) directory.remember(mri, name);
  return JSON.parse(toMessage(RID, raw(emotions), directory)!.reactions ?? 'null') as Record<string, { usernames: string[] }> | null;
}

const change = (emotions: Emotions, code: string, add: boolean) => reactionChange(raw(emotions), code, reactionKey(code), ME, add);

test('keys that draw the same are one reaction of all their people', () => {
  assert.deepEqual(shown([['coolrobot', [ADA, BOB]], ['smilerobot', [ME, '8:ORGID:ADA']], ['sadrobot', []]]), { ':robot:': { usernames: ['Sam', 'Sam', 'Me'] } });
  assert.equal(Object.keys(shown([['yes-tone3', [ADA]], ['1f44d_thumbsup-tone3', [ME]], ['like', [BOB]]])!).length, 2);
  assert.deepEqual(shown([['party;0-frc-d4-aa', [ADA]], ['party;0-frc-d4-bb', [ME]]]), { ':party:': { usernames: ['Sam', 'Me'] } });
});

test('a reaction joins the key already on the message', () => {
  assert.deepEqual(change([['sadrobot', [ADA]], ['coolrobot', [ADA, BOB]]], 'robot', true), ['coolrobot']);
  assert.deepEqual(change([['sadrobot', [ADA]], ['coolrobot', [BOB]]], ':robot:', true), ['sadrobot']);
  assert.deepEqual(change([['coolrobot', []]], 'robot', true), ['smilerobot']);
  assert.deepEqual(change([['1f44d_x-tone2', [ADA]]], 'thumbsup_tone2', true), ['1f44d_x-tone2']);
  assert.deepEqual(change([['1f44d_x-tone2', [ADA]]], 'thumbsup', true), ['like']);
  assert.deepEqual(change([['sadrobot', [ADA, BOB]], ['smilerobot', [ME]]], 'robot', true), []);
});

test('removing a reaction takes off every key of mine that draws it', () => {
  assert.deepEqual(change([['sadrobot', [ADA, ME]], ['coolrobot', ['8:ORGID:me']], ['smilerobot', [BOB]]], 'robot', false), ['sadrobot', 'coolrobot']);
  assert.deepEqual(change([['coolrobot', [ADA]]], 'robot', false), ['coolrobot']);
  assert.deepEqual(change([], 'robot', false), ['smilerobot']);
});

test('a reaction without a key of ours can still be joined and left', () => {
  const odd: Emotions = [['likeWithFaceMSER', [ADA, ME]], ['party;0-frc-d4-bb', [ADA]]];
  assert.deepEqual(change(odd, 'likeWithFaceMSER', false), ['likeWithFaceMSER']);
  assert.deepEqual(change(odd, 'party', true), ['party;0-frc-d4-bb']);
  assert.deepEqual(reactionChange(raw(odd), 'fiesta', 'party;0-frc-d4-cc', ME, true), ['party;0-frc-d4-bb']);
  assert.equal(change(odd, 'not_an_emoji', true), null);
});

test('following or acknowledging a message is no reaction', () => {
  assert.equal(shown([['follow', [ADA]], ['acks', ['8:orgid:zed']]]), null);
  assert.deepEqual(unknownPeople([raw([['acks', ['8:orgid:zed']]])], new TeamsDirectory(), ME), [ADA]);
});

test('a skin tone goes on the person of a joined glyph', () => {
  const code = reactionCode('persondeveloper-tone3');
  assert.equal(unicodeOfShortcode(code) ?? code, '\u{1F9D1}\u{1F3FD}\u200D\u{1F4BB}');
  assert.equal(reactionKey(code), 'persondeveloper-tone3');
});

function actions(answer: () => object) {
  const sent: [string, unknown][] = [];
  const client = {
    me: ME,
    customReaction: () => undefined,
    conversation: async (_rid: string, tail: string[], query = '') => `${tail.join('/')}?${query}`,
    chat: async (method: string, _url: string, body?: { emotions: { key: string } }) => {
      if (method === 'GET') return { status: 200, body: answer() };
      sent.push([method, body?.emotions.key]);
      return { status: 200, body: {} };
    },
  };
  return { sent, actions: new TeamsMessageActions(client as unknown as TeamsClient, async () => {}) };
}

test('reacting reads the message, then writes the keys it needs', async () => {
  const robots = raw([['sadrobot', [ADA, ME]], ['coolrobot', [ME]], ['1f525_fire', [ADA]]]);
  const { sent, actions: act } = actions(() => robots);
  await act.react(RID, `${RID}/500`, ':robot:', true);
  assert.deepEqual(sent, []);
  await act.react(RID, `${RID}/500`, ':robot:', false);
  await act.react(RID, `${RID}/500`, 'fire', true);
  assert.deepEqual(sent, [['DELETE', 'sadrobot'], ['DELETE', 'coolrobot'], ['PUT', '1f525_fire']]);
});

test('a reaction on a message Teams cannot give is sent under its usual key', async () => {
  const { sent, actions: act } = actions(() => { throw new TeamsError('http_404', 404); });
  await act.react(RID, `${RID}/500`, 'robot', true);
  assert.deepEqual(sent, [['PUT', 'smilerobot']]);
  const offline = actions(() => { throw new TeamsError('network'); });
  await assert.rejects(offline.actions.react(RID, `${RID}/500`, 'robot', true));
  assert.deepEqual(offline.sent, []);
});
