import assert from 'node:assert/strict';
import { test } from 'node:test';

import { messageLimit, overLimit, splitLongText } from './longText.ts';

const settings = (max: unknown, convert: boolean, uploads: boolean) => [
  { _id: 'Message_MaxAllowedSize', value: max },
  { _id: 'Message_AllowConvertLongMessagesToAttachment', value: convert },
  { _id: 'FileUpload_Enabled', value: uploads },
];

test('the limit and the file come from the public settings', () => {
  assert.deepEqual(messageLimit(settings(5000, true, true)), { units: 5000, asFile: true });
  assert.deepEqual(messageLimit(settings(5000, false, true)), { units: 5000, asFile: false });
  assert.deepEqual(messageLimit(settings(5000, true, false)), { units: 5000, asFile: false });
  assert.equal(messageLimit(settings(0, true, true)), null);
  assert.equal(messageLimit([]), null);
});

test('the length counts UTF-16 units, as the server does', () => {
  const limit = { units: 5000, asFile: true };
  assert.equal(overLimit(limit, 'é'.repeat(5000)), null);
  assert.equal(overLimit(limit, '😀'.repeat(2500)), null);
  assert.equal(overLimit(limit, '😀'.repeat(2501)), limit);
  assert.equal(overLimit(null, 'a'.repeat(9000)), null);
});

test('a quote stays the message and the words go in the file', () => {
  const link = '[ ](https://chat.example.org/channel/general?msg=abc)';
  assert.deepEqual(splitLongText(`${link} long words`), { links: link, words: 'long words' });
  assert.deepEqual(splitLongText(' long words '), { links: '', words: 'long words' });
});
