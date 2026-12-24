import assert from 'node:assert/strict';
import { test } from 'node:test';

import { blocksBody, namesMe } from './blocks.ts';
import { mrkdwnToMarkdown } from './translator.ts';

const only = (known: string, name: string) => (id: string) => (id === known ? name : null);
const resolver = { username: only('U001', 'alice'), roomName: only('C001', 'general'), groupName: only('S001', 'devs') };
const said = (message: Record<string, unknown>) => blocksBody(message, typeof message.text === 'string' ? message.text : '', (text) => mrkdwnToMarkdown(text, resolver));
const plain = (text: string) => ({ type: 'plain_text', text });
const mrkdwn = (text: string) => ({ type: 'mrkdwn', text });

test("an app's message reads from its blocks rather than its summary", () => {
  assert.equal(said({ text: 'New alert', blocks: [
    { type: 'header', text: plain('Disk full :fire:') },
    { type: 'section', text: mrkdwn('*db1* by <@U001> &amp; <!subteam^S001>'), fields: [mrkdwn('*Env*\nprod'), plain('a &lt; b *kept*')], accessory: { type: 'button', text: plain('Open'), url: 'https://ci.example/1' } },
    { type: 'divider' },
    { type: 'context', elements: [{ type: 'image', image_url: 'https://ci.example/a.png', alt_text: 'logo' }, mrkdwn('since <#C001>'), plain('09:00')] },
    { type: 'actions', elements: [{ type: 'button', text: plain('Runbook'), url: 'https://ci.example/r' }, { type: 'button', text: plain('Mute') }] },
  ] }), '**Disk full 🔥**\n**db1** by @alice & @devs\n**Env**\nprod\na < b *kept*\n[Open](https://ci.example/1)\nsince #general 09:00\n[Runbook](https://ci.example/r)');
});

test("the composer's rich text is read only without text", () => {
  const part = (type: string, elements: unknown[], over = {}) => ({ type, elements, ...over });
  const text = (value: string, style?: Record<string, boolean>) => ({ type: 'text', text: value, style });
  const blocks = [part('rich_text', [
    part('rich_text_section', [text('a <b> & '), text('bold ', { bold: true, italic: true }), { type: 'user', user_id: 'U001' }, text(' '), { type: 'channel', channel_id: 'C001' },
      text(' '), { type: 'broadcast', range: 'here' }, text(' '), { type: 'usergroup', usergroup_id: 'S001' }, { type: 'emoji', name: 'fire' },
      { type: 'link', url: 'https://x.test/?a=1&b=2', text: 'the doc' }, text('\n')]),
    part('rich_text_list', [part('rich_text_section', [text('two')]), part('rich_text_section', [text('x', { code: true })])], { style: 'ordered', offset: 1 }),
    part('rich_text_list', [part('rich_text_section', [text('deep')])], { style: 'bullet', indent: 1 }),
    part('rich_text_quote', [text('said\nso')]),
    part('rich_text_preformatted', [text('if a < b {\n')]),
  ])];
  assert.equal(said({ blocks }), 'a <b> & **_bold_** @alice #general @here @devs🔥[the doc](https://x.test/?a=1&b=2)\n2. two\n3. `x`\n  - deep\n> said\n> so\n```\nif a < b {\n```');
  assert.equal(said({ text: 'as *typed*', blocks }), 'as **typed**');
});

test('a block that is not drawn says what it is when nothing else does', () => {
  const odd = [{ type: 'data_visualization' }, { type: 'divider' }];
  assert.equal(said({ blocks: odd }), '[data visualization]');
  assert.equal(said({ text: 'summary', blocks: odd }), 'summary');
  assert.equal(said({ blocks: [
    { type: 'table', rows: [[{ type: 'raw_text', text: 'a' }, { type: 'raw_number', value: 2 }]] },
    { type: 'video', title: plain('Demo'), title_url: 'https://v.example/1' },
    { type: 'image', image_url: 'https://i.example/a.png', alt_text: 'graph' },
    { type: 'image', image_url: 'https://media.giphy.com/a.gif', alt_text: 'in the attachments' },
    { type: 'call', call: { v1: { name: 'Standup', join_url: 'https://meet.example/1' } } },
  ] }), 'a | 2\n[Demo](https://v.example/1)\n[graph](https://i.example/a.png)\n[Standup](https://meet.example/1)');
});

test('a mention counts labelled, grouped or in the blocks, and never as plain text', () => {
  const mine = (message: Record<string, unknown>) => namesMe(message, 'U000', (id) => id === 'S001');
  for (const text of ['hey <@U000>', '<@U000|me>', '<!here|here>', '<!channel>', '<!everyone>', '<!subteam^S001|@devs>']) assert.equal(mine({ text }), true, text);
  for (const text of ['<@U0001>', '<!subteam^S002>', '@me', '<https://x.test/@U000>', '']) assert.equal(mine({ text }), false, text);
  const rich = (element: Record<string, unknown>) => ({ blocks: [{ type: 'rich_text', elements: [{ type: 'rich_text_section', elements: [element] }] }] });
  assert.equal(mine(rich({ type: 'user', user_id: 'U000' })), true);
  assert.equal(mine(rich({ type: 'usergroup', usergroup_id: 'S001' })), true);
  assert.equal(mine(rich({ type: 'broadcast', range: 'channel' })), true);
  assert.equal(mine(rich({ type: 'text', text: '<@U000>' })), false);
  assert.equal(mine({ blocks: [{ type: 'section', text: mrkdwn('<@U000>') }] }), true);
});
