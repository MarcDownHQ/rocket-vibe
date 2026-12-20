import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  PersonalActions,
  configured,
  defaults,
  translate,
  valid,
  type Preferences,
  type Transport,
} from '../../../packages/message-actions/src/translation.ts';

const message = { room: 'a', id: '1', text: 'Hi' };
const libre: Preferences = { ...defaults('th'), provider: 'libre', endpoint: 'https://example.test/' };
const experimental: Preferences = { ...defaults('th'), provider: 'experimental' };
const signal = new AbortController().signal;

test('Automatic Google needs an unlock at dispatch, even with saved settings', async () => {
  let enabled = false;
  const calls: string[] = [];
  const send: Transport = async (url, init) => {
    calls.push(url);
    assert.equal(new URL(url).hostname, 'translate.googleapis.com');
    assert.equal(new URL(url).searchParams.get('tl'), 'th');
    assert.equal(new URLSearchParams(init.body).get('q'), message.text);
    assert.deepEqual(init.headers, { 'Content-Type': 'application/x-www-form-urlencoded' });
    return { src: 'en', sentences: [{ trans: 'สวัส' }, { trans: 'ดี' }] };
  };
  const data = new PersonalActions(experimental, send, () => enabled);
  await assert.rejects(translate(experimental, 'Hi', send, signal));
  await data.run(message);
  assert.equal(data.prefs.provider, 'off');
  enabled = true;
  await data.run(message, true);
  data.setRules(data.withRule('a', 'en').rules);
  await data.run({ ...message, room: 'b' }, true);
  assert.equal(calls.length, 0);
  await data.run(message, true);
  assert.deepEqual(data.result(message), { state: 'ready', value: { source: 'en', target: 'th', text: 'สวัสดี' } });
  enabled = false;
  await data.run({ ...message, id: '2' }, true);
  await data.run(message);
  assert.equal(data.result(message), undefined);
  assert.equal(calls.length, 1);
});

test('placeholders protect formatting and fail closed on missing or duplicated tokens', async () => {
  const text = 'Hi **@Sam**\n`secret` https://example.test :wave:';
  const value = await translate(
    libre,
    text,
    async (url, { body }) => {
      assert.equal(url, 'https://example.test/translate');
      const { q } = JSON.parse(body);
      assert.equal(q, 'Hi [RVX1][RVX2][RVX3][RVX4][RVX5] [RVX6] [RVX7]');
      return { translatedText: q.replace('Hi', 'Hi!'), detectedLanguage: { language: 'en' } };
    },
    signal,
  );
  assert.equal(value.text, text.replace('Hi', 'Hi!'));
  for (const translatedText of ['wrong', '[RVX1][RVX1]', '[RVX2][RVX1]']) {
    await assert.rejects(translate(libre, 'Hi @Sam #room', async () => ({ translatedText }), signal));
  }
});
test('documented providers use isolated credentials and validated endpoints', async () => {
  assert.equal(valid({ ...libre, endpoint: 'http://example.test' }), false);
  assert.equal(valid({ ...libre, endpoint: 'https://user@example.test/' }), false);
  const cloud = await translate(
    { ...defaults('fr'), provider: 'google', key: 'test' },
    'Hi',
    async (url, init) => {
      assert.equal(new URL(url).hostname, 'translation.googleapis.com');
      assert.equal(init.headers['X-Goog-Api-Key'], 'test');
      return { data: { translations: [{ translatedText: 'Salut', detectedSourceLanguage: 'en' }] } };
    },
    signal,
  );
  const ai = await translate(
    { ...libre, provider: 'openai', model: 'test', target: 'fr', key: 'other' },
    'Hi',
    async (url, init) => {
      assert.equal(url, 'https://example.test/chat/completions');
      assert.equal(init.headers.Authorization, 'Bearer other');
      assert.deepEqual(JSON.parse(init.body).messages[1], { role: 'user', content: 'Hi' });
      return { choices: [{ message: { content: JSON.stringify({ source: 'en', text: 'Salut' }) } }] };
    },
    signal,
  );
  assert.deepEqual(ai, cloud);
});
test('automatic rules are scoped, deduplicated and invalidated on edits or provider changes', async () => {
  let count = 0;
  const data = new PersonalActions(libre, async () => {
    count++;
    return { translatedText: 'Test', detectedLanguage: { language: 'fr' } };
  });
  await data.run(message, true);
  data.setRules(data.withRule('a', 'en').rules);
  await data.run({ ...message, room: 'b' }, true);
  assert.equal(count, 0);
  await data.run(message, true);
  await data.run(message, true);
  assert.equal(count, 1);
  assert.equal(data.result(message)?.state, 'hidden');
  await data.run(message);
  assert.equal(data.result(message)?.state, 'ready');
  assert.equal(data.result({ ...message, text: 'changed' }), undefined);
  data.configure(configured(data.prefs, { ...libre, key: 'new' }));
  assert.equal(data.rule('a'), undefined);
  assert.equal(data.result(message), undefined);
});
test('hiding in flight discards late results and errors do not retry', async () => {
  const data = new PersonalActions(libre, async () => ({ translatedText: 'Hello' }));
  const pending = data.run(message);
  data.hide(message);
  await pending;
  assert.equal(data.result(message)?.state, 'hidden');
  let calls = 0;
  const failing = new PersonalActions(
    experimental,
    async () => {
      calls++;
      return { sentences: [{ trans: 'partial' }, {}] };
    },
    () => true,
  );
  await failing.run(message);
  assert.equal(failing.result(message)?.state, 'failed');
  assert.equal(calls, 1);
});
