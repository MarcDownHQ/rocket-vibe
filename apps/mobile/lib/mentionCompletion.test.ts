import assert from 'node:assert/strict';
import { describe, test } from 'node:test';

import {
  completeMention,
  detectMentionToken,
  type MentionCandidate,
} from './mentionCompletion.ts';

describe('detectMentionToken', () => {
  test('finds the open token just before the cursor', () => {
    assert.deepEqual(detectMentionToken('hello @al', 9), { start: 6, query: 'al' });
  });

  test('a bare @ suggests (empty query)', () => {
    assert.deepEqual(detectMentionToken('@', 1), { start: 0, query: '' });
  });

  test('lowercases the query, keeps the start intact', () => {
    assert.deepEqual(detectMentionToken('@ALice', 6), { start: 0, query: 'alice' });
  });

  test('does not trigger in the middle of an email address', () => {
    assert.equal(detectMentionToken('marc@barrut.me', 14), null);
  });

  test('an accented letter before the @ also blocks it', () => {
    assert.equal(detectMentionToken('café@bar', 8), null);
  });

  test('a space in the query closes the token', () => {
    assert.equal(detectMentionToken('@alice goodbye', 14), null);
  });

  test('the token is the one BEFORE the cursor, not the end of the text', () => {
    assert.deepEqual(detectMentionToken('@alice goodbye', 3), { start: 0, query: 'al' });
  });

  test('accepts dots, hyphens and underscores', () => {
    assert.deepEqual(detectMentionToken('@jane.van_dyk-2', 15), {
      start: 0,
      query: 'jane.van_dyk-2',
    });
  });

  test('an out-of-bounds cursor is clamped into the text', () => {
    assert.deepEqual(detectMentionToken('@al', 99), { start: 0, query: 'al' });
  });
});

describe('completeMention', () => {
  const candidates: MentionCandidate[] = [
    { username: 'bob', uid: 'u2' },
    { username: 'alice', uid: 'u1' },
    { username: 'ali', uid: 'u3' },
    { username: 'pascal', uid: 'u4' },
  ];

  test('exact, then prefix, then substring', () => {
    assert.deepEqual(
      completeMention('ali', candidates).map((c) => c.username),
      ['ali', 'alice'],
    );
  });

  test('empty query: all, in arrival order, special ones last', () => {
    assert.deepEqual(
      completeMention('', candidates).map((c) => c.username),
      ['bob', 'alice', 'ali', 'pascal', 'all', 'here'],
    );
  });

  test('a person comes before a special mention at equal quality', () => {
    // `al` is a prefix of `alice`, `ali` AND `all`.
    assert.deepEqual(
      completeMention('al', candidates).map((c) => c.username),
      ['alice', 'ali', 'all', 'pascal'],
    );
  });

  test('special ones match like the others', () => {
    assert.deepEqual(
      completeMention('here', []).map((c) => c.username),
      ['here'],
    );
  });

  test('case-insensitive, original username kept', () => {
    const r = completeMention('ALI', [{ username: 'Alice', uid: 'u1' }]);
    assert.deepEqual(
      r.map((c) => c.username),
      ['Alice'],
    );
  });

  test('deduplicates by username, first occurrence wins', () => {
    const r = completeMention('bob', [
      { username: 'bob', uid: 'u2' },
      { username: 'BOB', uid: 'u9' },
    ]);
    assert.deepEqual(r, [{ username: 'bob', uid: 'u2' }]);
  });

  test('respects the limit', () => {
    const many = Array.from({ length: 40 }, (_, i) => ({
      username: `user${i}`,
      uid: `u${i}`,
    }));
    assert.equal(completeMention('user', many, 5).length, 5);
  });

  test('no match: empty list', () => {
    assert.deepEqual(completeMention('zz', candidates), []);
  });
});

test('multi-word completion stays open across accents and spaces', () => {
  assert.deepEqual(detectMentionToken('hi @Léa D', 9, true), { start: 3, query: 'léa d' });
  assert.equal(detectMentionToken('abc@Léa D', 9, true), null);
  assert.equal(detectMentionToken('hi @Léa D', 9), null);
});

describe('server candidates and display names', () => {
  test('a one-word accented query stays open', () => {
    assert.deepEqual(detectMentionToken('hi @Jé', 6), { start: 3, query: 'jé' });
  });

  test('matches the display name, case and accents folded', () => {
    const people: MentionCandidate[] = [
      { username: 'jdoe', uid: 'u1', name: 'Jérôme Doe' },
      { username: 'ada', uid: 'u2', name: 'Ada Lovelace' },
    ];
    assert.deepEqual(completeMention('jero', people).map((c) => c.username), ['jdoe']);
    assert.deepEqual(completeMention('love', people).map((c) => c.username), ['ada']);
  });

  test('local authors first, then the server, deduplicated by username', () => {
    const local: MentionCandidate[] = [{ username: 'Chris Local', uid: 'u1' }];
    const remote: MentionCandidate[] = [
      { username: 'chris local', uid: 'u1', remote: true },
      { username: 'Christine Remote', uid: 'u3', remote: true },
    ];
    assert.deepEqual(completeMention('chri', [...local, ...remote], 12, []).map((c) => c.username), ['Chris Local', 'Christine Remote']);
  });

  test('a server answer stays even when it matched on a field the app does not see', () => {
    const remote: MentionCandidate[] = [{ username: 'Ada Lovelace', uid: 'u2', remote: true }];
    assert.deepEqual(completeMention('ada.l@example', remote, 12, []).map((c) => c.username), ['Ada Lovelace']);
    assert.deepEqual(completeMention('zz', [{ username: 'bob', uid: 'u1' }], 12, []), []);
  });

  test('the provider chooses the group mentions', () => {
    assert.deepEqual(completeMention('', [], 12, ['Everyone']).map((c) => c.username), ['Everyone']);
    assert.deepEqual(completeMention('ch', [], 12, ['channel', 'all', 'here']).map((c) => c.username), ['channel']);
  });
});
