import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  PersonalActions,
  newAction,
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

function batchReply(parts: unknown[], source = 'fr') {
  const reply = [null, [[[null, null, null, null, null, parts]]], source];
  return ")]}'\n\n" + JSON.stringify([['di', 42], ['wrb.fr', 'MkEWBc', JSON.stringify(reply)]]);
}

test('native Google uses one unlocked RPC, preserves tokens and respects segment spacing', async () => {
  let enabled = false;
  let calls = 0;
  const data = new PersonalActions(
    experimental,
    async (url, init) => {
      calls++;
      assert.equal(url, 'https://translate.google.com/_/TranslateWebserverUi/data/batchexecute?rpcids=MkEWBc');
      assert.equal(init.responseType, 'text');
      assert.deepEqual(init.headers, { 'Content-Type': 'application/x-www-form-urlencoded' });
      const args = JSON.stringify([['Bonjour [RVX1] & "merci".', 'auto', 'th', true], [null]]);
      assert.deepEqual(JSON.parse(new URLSearchParams(init.body).get('f.req')!), [[['MkEWBc', args, null, 'generic']]]);
      return batchReply([['สวัส'], ['ดี [RVX1]'], ['ขอบคุณ', null, true]]);
    },
    () => enabled,
    'batch',
  );
  const row = { ...message, text: 'Bonjour @Sam & "merci".' };
  await data.run(row);
  assert.equal(calls, 0);
  enabled = true;
  data.setRules(data.withRule(row.room, 'fr').rules);
  await data.run(row, true);
  assert.equal(calls, 1);
  assert.deepEqual(data.result(row), {
    state: 'ready',
    value: { source: 'fr', target: 'th', text: 'สวัสดี @Sam ขอบคุณ' },
  });
});

test('native Google rejects bad envelopes, partial results and missing placeholders without retrying', async () => {
  for (const raw of [
    '<html>Blocked</html>',
    batchReply([['Hello [RVX1]']]).replace('MkEWBc', 'other'),
    batchReply([['Hello [RVX1]'], null]),
    batchReply([['Hello']]),
    batchReply([]),
  ]) {
    let calls = 0;
    const send = async () => {
      calls++;
      return raw;
    };
    await assert.rejects(translate(experimental, 'Bonjour @Sam', send, signal, true, 'batch'));
    assert.equal(calls, 1);
  }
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

test('custom triggers filter locally, deduplicate and coexist with translation', async () => {
  const calls: string[] = [];
  const data = new PersonalActions(defaults('en'), async (url, init) => {
    calls.push(url);
    assert.equal(init.headers.Authorization, 'Bearer personal');
    assert.deepEqual(JSON.parse(init.body), { text: 'Hi', instruction: 'Lookup' });
    return { text: 'Found' };
  });
  const draft = {
    ...newAction(),
    name: 'Find',
    key: 'personal',
    endpoint: 'https://example.test/check',
    instruction: 'Lookup',
  };
  for (const endpoint of ['http://example.test', 'https://user@example.test', 'https://example.test/?key=x']) {
    assert.equal(data.adding({ ...draft, endpoint }), undefined);
  }
  assert.equal(data.adding({ ...draft, prompt: true }), undefined);
  data.setActions(data.adding(draft)!);
  assert.equal(data.adding(draft), undefined);
  const a = data.action('Find')!;
  await data.runAction(message, a, true);
  assert.equal(calls.length, 0);
  data.setActions(data.trigger(a, 'a', ' HI '));
  const active = data.action('Find')!;
  await data.runAction({ ...message, room: 'b' }, active, true);
  await data.runAction({ ...message, text: 'Bye' }, active, true);
  assert.equal(calls.length, 0);
  await Promise.all([data.runAction(message, active, true), data.runAction(message, active, true)]);
  assert.deepEqual(calls, [draft.endpoint]);
  assert.deepEqual(data.result(message, 'Find'), { state: 'custom', text: 'Found' });
  data.configure(configured(data.prefs, libre));
  assert.equal(data.result(message, 'Find')?.state, 'custom');
  data.hide(message, 'Find');
  await data.runAction(message, active, true);
  assert.equal(calls.length, 1);
  data.setActions(data.trigger(active, 'a'));
  await data.runAction({ ...message, id: '2' }, data.action('Find')!, true);
  assert.equal(calls.length, 1);
  data.setActions(data.removing(data.action('Find')!));
  assert.equal(data.result(message, 'Find'), undefined);
  await data.runAction(message, active);
  assert.equal(calls.length, 1);
});

test('removing a trigger aborts its pending request and ignores a late result', async () => {
  let signal: AbortSignal | undefined;
  const data = new PersonalActions(defaults('en'), async (_url, init) => {
    signal = init.signal;
    return { text: 'late' };
  });
  data.setActions(data.adding({ ...newAction(), name: 'Check', endpoint: 'https://example.test' })!);
  data.setActions(data.trigger(data.action('Check')!, 'a', ''));
  const check = data.action('Check')!;
  const pending = data.runAction(message, check, true);
  data.setActions(data.trigger(check, 'a'));
  assert.ok(signal?.aborted);
  await pending;
  assert.equal(data.result(message, 'Check'), undefined);
});

test('draft review sends the translation back to the detected source without changing preferences', async () => {
  const calls: string[][] = [];
  const data = new PersonalActions(libre, async (_, { body }) => {
    const { q, target } = JSON.parse(body);
    calls.push([q, target]);
    return target === 'fr'
      ? { translatedText: 'Bonjour', detectedLanguage: { language: 'en' } }
      : { translatedText: 'Hello', detectedLanguage: { language: 'fr' } };
  });
  assert.deepEqual(await data.reviewDraft('Hi', ' FR ', signal, () => true), {
    forward: { source: 'en', target: 'fr', text: 'Bonjour' },
    back: { source: 'fr', target: 'en', text: 'Hello' },
  });
  assert.deepEqual(calls, [
    ['Hi', 'fr'],
    ['Bonjour', 'en'],
  ]);
  assert.equal(data.prefs.target, 'th');
});

test('draft review discards stale results and stops after cancellation or an unknown source', async () => {
  for (const reason of ['edited', 'cancelled', 'unknown', 'same', 'reverse failed', 'edited during reverse']) {
    const controller = new AbortController();
    let current = true;
    let calls = 0;
    const data = new PersonalActions(libre, async () => {
      calls++;
      if (reason === 'cancelled') controller.abort();
      if (reason === 'edited' || (calls === 2 && reason === 'edited during reverse')) current = false;
      if (calls === 2 && reason === 'reverse failed') throw Error('unavailable');
      const language = reason === 'unknown' ? 'und' : reason === 'same' ? 'fr' : 'en';
      return { translatedText: 'Bonjour', detectedLanguage: { language } };
    });
    await assert.rejects(data.reviewDraft('Hi', 'fr', controller.signal, () => current));
    assert.equal(calls, reason === 'reverse failed' || reason === 'edited during reverse' ? 2 : 1, reason);
  }
});
