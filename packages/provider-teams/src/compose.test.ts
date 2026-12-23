import assert from 'node:assert/strict';
import { test } from 'node:test';
import { composeEdit, toHtml } from './compose.ts';
import { TeamsDirectory, bodyText, editableText, htmlToMarkdown, learnMentioned } from './translate.ts';

type Doc = Record<string, unknown>;
const ITEM = 'http://schema.skype.com';

/** What editing a message from Teams leaves of `html`, its text `from` changed to `to`. */
function edited(html: string, from: string, to: string): string {
  const current = { messagetype: 'RichText/Html', content: html };
  const text = bodyText(current);
  assert.ok(text.includes(from), text);
  return String(composeEdit(current, undefined, text.replace(from, to), new TeamsDirectory()).content);
}

test('an edit keeps what the text does not show', () => {
  const clip = `<video itemtype="${ITEM}/AMSVideo" src="https://x/v" width="20">clip</video>`;
  const sticker = `<img itemtype="${ITEM}/Sticker" src="https://other.example/s.png" height="9">`;
  const color = '<p><span style="color:red">red <u>u</u></span></p>';
  const html = `${color}${clip}<p>&nbsp;</p><p>typo</p><p>${sticker}</p><p><font>end</font></p>`;
  assert.equal(edited(html, 'typo', 'typo'), html);
  assert.equal(edited(html, 'typo', 'fixed'), html.replace('typo', 'fixed'));
  assert.equal(edited(html, 'red u', 'blue'), html.replace(color, '<p>blue</p>'));
  assert.equal(edited(html, '\n\ntypo\n\nend', ''), color + clip + sticker);
  assert.equal(edited(`<p>a ${sticker} b</p>`, 'a', 'c'), `<p>c b</p>${sticker}`);
});

test('an edit changes blank lines and lists whole', () => {
  const html = '<p>a</p><p>&nbsp;</p><p>b</p><ul><li>x</li><li>y</li></ul><p>c</p>';
  assert.equal(edited(html, 'a\n\nb', 'a\nb'), html.replace('<p>&nbsp;</p>', ''));
  assert.equal(edited(html, 'b', '\nb'), html.replace('<p>b', '<p>&nbsp;</p><p>b'));
  assert.equal(edited(html, '- y', '- y\n- z'), html.replace('<li>y</li>', '<li>y</li><li>z</li>'));
  assert.equal(edited('<p>a</p>', 'a', 'a\nb'), '<p>a</p><p>b</p>');
  assert.equal(edited('text <b>bold</b> end', 'end', 'fin'), '<p>text <b>bold</b> fin</p>');
  assert.equal(edited('<p>x</p>', 'x', ''), '<p></p>');
  assert.equal(edited('<img src="https://x/a.png">', '', 'new'), '<p>new</p><img src="https://x/a.png">');
});

test('an edit keeps the words that only look like markdown', () => {
  const html = '<p>__init__ and 2*3*4</p><p>old</p>';
  assert.equal(edited(html, 'old', 'new'), html.replace('old', 'new'));
  assert.equal(edited(html, 'and', 'or'), html.replace('and', 'or'));
});

test('an edit keeps mentions, cards and forwards', () => {
  const ada = `<span itemtype="${ITEM}/Mention" itemscope="" itemid="3">Ada</span>`;
  const card = `<span itemtype="${ITEM}/InputExtension" itemid="k1"></span>`;
  const forward = `<blockquote itemtype="${ITEM}/Forward"><p>theirs</p></blockquote>`;
  const one = '8:orgid:11111111-1111-4111-8111-111111111111', two = '8:orgid:22222222-2222-4222-8222-222222222222';
  const old = {
    mentions: JSON.stringify([{ itemid: 3, mri: one, displayName: 'Ada' }, { itemid: 9, mri: two }]),
    originalMessageContext: '{}', qtdMsgs: '[]', emotions: [], cards: JSON.stringify([{ cardClientId: 'k1' }, { cardClientId: 'loop' }]),
  };
  const current = { id: '7', messagetype: 'RichText/Html', content: `<p>${ada}</p>${forward}${card}<p>old</p>`, properties: old };
  const directory = new TeamsDirectory();
  learnMentioned(current, directory);
  directory.remember(two, 'Bob');
  const text = editableText(bodyText(current), directory.mentionNames()).replace('old', '@Bob new');
  const body = composeEdit(current, undefined, text, directory);
  const bob = ada.replace('"3"', '"4"').replace('Ada', 'Bob');
  assert.equal(body.content, `<p>${ada}</p>${forward}${card}<p>${bob} new</p>`);
  const properties = body.properties as Doc;
  assert.deepEqual((JSON.parse(String(properties.mentions)) as Doc[]).map((m) => [m.mri, m.itemid]), [[one, 3], [two, 4]]);
  assert.equal(properties.originalMessageContext, '{}');
  assert.equal(properties.cards, old.cards);
  assert.equal(properties.emotions, undefined);
  assert.throws(() => composeEdit({ messagetype: 'RichText/Media_AudioMsg', content: '<URIObject/>' }, undefined, 'x', directory), /not_editable/);
});

test('lists keep their levels and their first number', () => {
  for (const [text, html] of [
    ['- a\n  - b\n  - c\n- d', '<ul><li>a<ul><li>b</li><li>c</li></ul></li><li>d</li></ul>'],
    ['1. a\n   - b\n2. c', '<ol><li>a<ul><li>b</li></ul></li><li>c</li></ol>'],
    ['- a\n\t1. b\n\t\t- c\n- d', '<ul><li>a<ol><li>b<ul><li>c</li></ul></li></ol></li><li>d</li></ul>'],
    ['3. c\n4. d', '<ol start="3"><li>c</li><li>d</li></ol>'],
    ['- a\n1. b', '<ul><li>a</li></ul><ol><li>b</li></ol>'],
    ['- a\n    - b\n  - c', '<ul><li>a<ul><li>b</li></ul><ul><li>c</li></ul></li></ul>'],
  ] as const) assert.equal(toHtml(text), html, text);
  for (const text of ['- a\n  - b\n- c', '3. a\n  1. b\n4. c']) assert.equal(htmlToMarkdown(toHtml(text)), text);
});

test('emphasis goes around links and code', () => {
  const link = '<a href="https://x.y/a_(b)">see [1]</a>';
  const bare = '<a href="https://x.y/a">https://x.y/a</a>';
  for (const [text, html] of [
    ['**go [see [1]](https://x.y/a_(b)) now**', `<b>go ${link} now</b>`],
    ['**see https://x.y/a**', `<b>see ${bare}</b>`],
    ['_see https://x.y/a_ b', `<i>see ${bare}</i> b`],
    ['~~https://x.y/a~~', `<s>${bare}</s>`],
    ['https://x.y/a_', '<a href="https://x.y/a_">https://x.y/a_</a>'],
    ['**run `a**b` now**', '<b>run <code>a**b</code> now</b>'],
    ['[a `b`](https://x.y/a) `c`', '<a href="https://x.y/a">a <code>b</code></a> <code>c</code>'],
    ['[x] (y) [z', '[x] (y) [z'],
  ] as const) assert.equal(toHtml(text), `<p>${html}</p>`, text);
});
