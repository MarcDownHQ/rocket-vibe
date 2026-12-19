import assert from 'node:assert/strict';
import { test } from 'node:test';

import { firstLink, linkEntry, proxied, publicLink, teamsEncode, youtubeEntry, youtubeId, youtubeVideo } from './linkPreviews.ts';

const AMS = 'https://fr-prod.asyncgw.teams.microsoft.com';
test('the first link of a draft, code left out and trailing punctuation dropped', () => {
  assert.equal(firstLink('see `https://in.code` then https://example.org/a?b=1.'), 'https://example.org/a?b=1');
  assert.equal(firstLink('```\nhttps://in.block\n```\n(https://example.org/x)'), 'https://example.org/x');
  assert.equal(firstLink('[label](https://example.org/l) and https://example.org/b'), 'https://example.org/l');
  assert.equal(firstLink('no link, ftp://example.org'), null);
  assert.equal(firstLink('https://contoso.sharepoint.com/x then https://example.org/next'), 'https://example.org/next');
});

test('tenant files and Teams links are never previewed', () => {
  for (const url of ['https://contoso.sharepoint.com/s', 'https://onedrive.live.com/x', 'https://1drv.ms/x', 'https://www.office.com/x', 'https://teams.microsoft.com/l/message/x', 'https://outlook.live.com/x']) {
    assert.equal(publicLink(url), false, url);
  }
  assert.equal(publicLink('https://www.youtube.com/watch?v=x'), true);
  assert.equal(publicLink('https://notsharepoint.com.example.org/'), true);
});

test('YouTube ids from watch, short and youtu.be addresses', () => {
  assert.equal(youtubeId('https://www.youtube.com/watch?v=AbC123xyz_0'), 'AbC123xyz_0');
  assert.equal(youtubeId('https://youtu.be/AbC123xyz_0?t=4'), 'AbC123xyz_0');
  assert.equal(youtubeId('https://m.youtube.com/shorts/AbC123xyz_0'), 'AbC123xyz_0');
  assert.equal(youtubeId('https://www.youtube.com/channel/AbC123xyz_0'), null);
  assert.equal(youtubeId('https://example.org/watch?v=AbC123xyz_0'), null);
});

test('Teams encodes a proxied address in lowercase hex', () => {
  assert.equal(teamsEncode('https://i.ytimg.com/vi/x_y/mqdefault.jpg?v=1'), 'https%3a%2f%2fi.ytimg.com%2fvi%2fx_y%2fmqdefault.jpg%3fv%3d1');
  assert.equal(proxied(`${AMS}/`, 'https://a.b/c'), `${AMS}/urlp/v1/url/content?url=https%3a%2f%2fa.b%2fc`);
});

test('a generic link entry from the preview service, as Teams web sends it', () => {
  const info = {
    url: 'https://example.org/', title: '\n  Example Domain  ', description: 'An example page.', category: 'generic',
    thumbnail: `${AMS}/urlp/v1/url/image/Thumbnail?url=https%3a%2f%2fexample.org%2fsocial.png`, thumbnail_meta: { width: 240, height: 240 },
  };
  assert.deepEqual(linkEntry('https://example.org/', info), {
    '@type': 'http://schema.skype.com/HyperLink',
    itemid: '0',
    url: 'https://example.org/',
    previewenabled: true,
    preview: {
      previewurl: `${AMS}/urlp/v1/url/image/Thumbnail?url=https%3a%2f%2fexample.org%2fsocial.png`,
      previewmeta: { width: 240, height: 240 },
      title: 'Example Domain',
      description: 'An example page.',
    },
  });
  assert.deepEqual(linkEntry('https://example.org/', { title: 'Two', description: 'of three' }), {
    '@type': 'http://schema.skype.com/HyperLink', itemid: '0', url: 'https://example.org/', previewenabled: true, preview: { title: 'Two', description: 'of three' },
  });
  assert.equal(linkEntry('https://example.org/', { title: 'Title alone' }), null);
  assert.equal(linkEntry('https://example.org/', { title: '  ', description: 'x' }), null);
});

test('a YouTube video gets the same entry, filled from oEmbed', () => {
  const video = youtubeVideo('AbC123xyz_0', { title: 'A test video', author_name: 'A channel', provider_name: 'YouTube' })!;
  assert.deepEqual(video, { id: 'AbC123xyz_0', title: 'A test video', author: 'A channel' });
  assert.equal(youtubeVideo('x', { error: 'Not Found' }), null);
  assert.deepEqual(youtubeEntry('https://youtu.be/AbC123xyz_0', video, AMS), {
    '@type': 'http://schema.skype.com/HyperLink',
    itemid: '0',
    url: 'https://youtu.be/AbC123xyz_0',
    previewenabled: true,
    preview: {
      previewurl: `${AMS}/urlp/v1/url/content?url=https%3a%2f%2fi.ytimg.com%2fvi%2fAbC123xyz_0%2fmqdefault.jpg`,
      title: 'A test video',
      description: 'A channel',
    },
  });
});
