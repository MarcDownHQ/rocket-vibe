import assert from 'node:assert/strict';
import { test } from 'node:test';

import { cardActivity } from './cards.ts';
import { TeamsDirectory, toMessage } from './translate.ts';

const wrap = (activity: unknown) =>
  `<URIObject type="SWIFT.1">Card - access it on <a href="https://go.skype.com/cards.unsupported">x</a>. <Title>Card</Title>`
  + `<Swift b64="${Buffer.from(JSON.stringify(activity)).toString('base64')}" /><Description /></URIObject>`;

test('a Workflows adaptive card becomes a card attachment', () => {
  const card = { type: 'AdaptiveCard', version: '1.5', body: [
    { type: 'Container', items: [{ type: 'ColumnSet', style: 'attention', columns: [
      { type: 'Column', items: [{ type: 'Image', style: 'person', url: 'https://x/icon.png' }] },
      { type: 'Column', items: [
        { type: 'TextBlock', text: '**[GIT] went down**', weight: 'bolder', size: 'medium' },
        { type: 'TextBlock', text: 'Uptime Kuma Alert', size: 'small', isSubtle: true },
      ] },
    ] }] },
    { type: 'FactSet', facts: [
      { title: 'Description', value: 'timeout of 48000ms exceeded' },
      { title: 'URL', value: '[https://git.example/](https://git.example/)' },
    ] },
    { type: 'ActionSet', actions: [
      { type: 'Action.OpenUrl', title: 'Visit Uptime Kuma', url: 'https://status.example/dashboard/49' },
      { type: 'Action.Submit', title: 'Ack' },
      { type: 'Action.OpenUrl', title: 'Bad', url: 'javascript:alert(1)' },
    ] },
    { type: 'TextBlock', text: 'hidden', isVisible: false },
  ] };
  const activity = { type: 'message/card', attachments: [{ contentType: 'application/vnd.microsoft.card.adaptive', content: card }] };
  assert.deepEqual(cardActivity(wrap(activity))?.cards, [{
    title: '[GIT] went down',
    text: 'Uptime Kuma Alert\n\n[Visit Uptime Kuma](https://status.example/dashboard/49)',
    fields: [
      { title: 'Description', value: 'timeout of 48000ms exceeded', short: false },
      { title: 'URL', value: '[https://git.example/](https://git.example/)', short: false },
    ],
    thumb_url: 'https://x/icon.png',
    color: '#e01e5a',
  }]);
});

test('hero and connector cards are read too', () => {
  const activity = { attachments: [
    { contentType: 'application/vnd.microsoft.card.hero', content: {
      title: 'Build 42', subtitle: 'passed', images: [{ url: 'https://ci.example/logo.png' }], buttons: [{ type: 'openUrl', title: 'Open', value: 'https://ci.example/42' }],
    } },
    { contentType: 'application/vnd.microsoft.teams.card.o365connector', content: {
      title: 'Deploy', themeColor: '0076D7', sections: [{
        activityTitle: 'prod', facts: [{ name: 'Version', value: '1.2' }],
        potentialAction: [{ '@type': 'OpenUri', name: 'Logs', targets: [{ os: 'default', uri: 'https://logs.example' }] }],
      }],
    } },
    { contentType: 'application/vnd.microsoft.card.signin', content: { text: 'x' } },
  ] };
  assert.deepEqual(cardActivity(wrap(activity))?.cards, [
    { title: 'Build 42', text: 'passed\n\n[Open](https://ci.example/42)', thumb_url: 'https://ci.example/logo.png' },
    { title: 'Deploy', text: 'prod\n\n[Logs](https://logs.example)', fields: [{ title: 'Version', value: '1.2', short: false }], color: '#0076d7' },
    { text: 'x' },
  ]);
});

test('a payload nobody can read is no card, one of nothing is still a card', () => {
  assert.equal(cardActivity('<URIObject>no payload</URIObject>'), null);
  assert.equal(cardActivity('<Swift b64="!!!" />'), null);
  const empty = wrap({ attachments: [{ contentType: 'application/vnd.microsoft.card.adaptive', content: { body: [] } }] });
  assert.deepEqual(cardActivity(empty), { text: '', cards: [{ title: 'Card' }] });
});

test('a bot card message shows its card under the bot name', () => {
  const activity = { attachments: [{ contentType: 'application/vnd.microsoft.card.adaptive',
    content: { body: [{ type: 'TextBlock', text: '**[GIT] is back online**', weight: 'bolder' }] } }] };
  const raw = (content: string) => ({
    id: '1796803808615', messagetype: 'RichText/Media_Card', contenttype: 'text',
    from: 'https://x/v1/users/ME/contacts/28:358f0194-6b0e-4dd3-af35-c24fe8a9ec87',
    imdisplayname: 'Workflows', originalarrivaltime: '2026-12-09T08:10:08.615Z', content,
  });
  const directory = new TeamsDirectory();
  const m = toMessage('19:c@thread.tacv2', raw(wrap(activity)), directory);
  assert.equal(m?.authorName, 'Workflows');
  assert.equal(m?.text, '');
  assert.equal(m?.attachments, '[{"title":"[GIT] is back online"}]');
  assert.equal(toMessage('19:c@thread.tacv2', raw('<URIObject>Card</URIObject>'), directory)?.systemType, 'rv-unsupported-card');
});
