import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { unescapeMarkdown } from './marks.ts';
import { bodyText, htmlToMarkdown } from './translate.ts';

const corpus = JSON.parse(readFileSync(new URL('../../../crates/rv-teams/tests/html.json', import.meta.url), 'utf8')) as Record<string, [string, string][]>;

for (const [group, cases] of Object.entries(corpus)) {
  test(`Teams HTML: ${group}`, () => {
    for (const [html, markdown] of cases) assert.equal(htmlToMarkdown(html), markdown, html);
  });
}

test('a plain message decodes its entities', () => {
  assert.equal(bodyText({ messagetype: 'Text', content: 'caf&eacute;&nbsp;&#8230;' }), 'café …');
});

test('escapes read back as the words they keep', () => {
  for (const [markdown, words] of [
    ['\\_\\_init\\_\\_ 2\\*3', '__init__ 2*3'],
    ['`a\\*b` C:\\\\_x C:\\Users 1\\. y', '`a\\*b` C:\\_x C:\\Users 1. y'],
    ['```\na\\*b\n```\n\\# x', '```\na\\*b\n```\n# x'],
  ] as const) assert.equal(unescapeMarkdown(markdown), words);
});
