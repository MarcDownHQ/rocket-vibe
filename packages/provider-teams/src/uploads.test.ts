import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { Session } from '@rocket-vibe/provider-api/session';
import type { TransportUpload, UploadRow, UploadStore } from '@rocket-vibe/provider-api/uploads';
import { TeamsTokens, type TeamsRoutes } from './auth.ts';
import { TeamsClient } from './client.ts';
import { fileAttachments, TeamsDirectory } from './translate.ts';
import { TeamsUploadQueue } from './uploads.ts';

type Doc = Record<string, unknown>;

const ME = '8:orgid:me';
const RID = '19:c@thread.tacv2';
const CHAT = 'https://emea.ng.msg.teams.microsoft.com';
const ROUTES: TeamsRoutes = {
  chat: CHAT, aggregator: 'https://teams.microsoft.com/api/csa/emea', trouter: 'https://go.trouter.teams.microsoft.com',
  registrar: 'https://teams.microsoft.com/registrar/prod', ams: 'https://fr-prod.asyncgw.teams.microsoft.com', middleTier: 'https://teams.microsoft.com/api/mt/emea', presence: 'https://presence.teams.microsoft.com', search: 'https://fr-prod.asyncgw.teams.microsoft.com/msgsearch',
};
const SESSION = {
  baseUrl: 'https://teams.microsoft.com', authToken: 'fixture', userId: ME, username: 'Me', kind: 'teams', siteUrl: null,
  teamsTenantId: 'tenant', teamsRefresh: 'fixture-refresh',
} as Session;

const WEB_URL = 'https://axxonefr757.sharepoint.com/sites/Test/Shared%20Documents/a.png';
const SITE = 'https://axxonefr757.sharepoint.com/sites/Test';

const SIGNED = 'https://storage.example/thumbnail?signature=fixture';
const IMAGE = new Uint8Array([255, 216, 255, 1]);

function fake(preview?: 'ready' | 'refused' | 'invalid' | 'oversize' | 'unavailable' | 'stalled') {
  let first = true;
  const calls: { method: string; url: string; body: Doc | null; headers: Headers; signal?: AbortSignal | null; data: BodyInit | null | undefined }[] = [];
  const fetcher = (async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input);
    const method = init?.method ?? 'GET';
    const body = typeof init?.body === 'string' && init.body.startsWith('{') ? (JSON.parse(init.body) as Doc) : null;
    calls.push({ method, url, body, headers: new Headers(init?.headers), signal: init?.signal, data: init?.body });
    const json = (b: unknown, status = 200) => new Response(JSON.stringify(b), { status });
    if (url.includes('/oauth2/v2.0/token')) return json({ access_token: String(init?.body).includes('ic3.teams.office.com') ? 'calling-fixture' : 'graph-fixture', expires_in: 3600 });
    if (url.endsWith('/me/joinedTeams?$select=id')) return json({ value: [{ id: 'group-1' }] });
    if (url.endsWith('/teams/group-1/channels?$select=id')) return json({ value: [{ id: RID }] });
    if (url.includes('/channels/') && url.includes('/filesFolder')) return json({ id: 'folder-1', parentReference: { driveId: 'drive-1' } });
    if (url.includes('/drives/drive-1/items/item-1?')) {
      return json({ id: 'item-1', name: 'a.png', webUrl: WEB_URL, sharepointIds: { siteUrl: SITE, listItemUniqueId: 'uniq-1' } });
    }
    if (preview && url.endsWith('/drives/drive-1/items/item-1/thumbnails?select=medium')) {
      if (preview === 'stalled') return new Promise<Response>(() => {});
      if (preview === 'ready' && first) {
        first = false;
        return json({ value: [] });
      }
      if (preview === 'unavailable') throw new Error('offline');
      return json({ value: [{ medium: { url: SIGNED, width: 176, height: 96 } }] });
    }
    if (url === SIGNED) {
      if (preview === 'invalid') return new Response('<html>sign in</html>');
      if (preview === 'oversize') return new Response(IMAGE, { headers: { 'content-length': '600000' } });
      return new Response(IMAGE);
    }
    if (url === ROUTES.ams + '/v1/objects/') return json({ id: '0-fr-preview' }, 201);
    if (url === ROUTES.ams + '/v1/objects/0-fr-preview/content/imgpsh') return json({}, preview === 'refused' ? 403 : 201);
    if (url.includes('/conversations/') && url.endsWith('/messages')) return json({ OriginalArrivalTime: 1792800000000 });
    return json({}, 404);
  }) as typeof fetch;
  const client = new TeamsClient(TeamsTokens.preset(SESSION, ROUTES, 'skype-fixture', 'bearer-fixture', { fetch: fetcher }), { fetch: fetcher });
  return { calls, client };
}

/** An in-memory upload table. */
function memoryStore() {
  const rows = new Map<string, UploadRow>();
  const store: UploadStore = {
    insert: async (l) => void rows.set(l.id, { ...l, status: 'pending', fileId: null }),
    listToSend: async () => [...rows.values()].filter((l) => l.status === 'pending'),
    claim: async (id) => { const l = rows.get(id); if (!l || l.status !== 'pending') return false; l.status = 'sending'; return true; },
    rearmInFlight: async (here) => { for (const l of rows.values()) if (l.status === 'sending' && !here.includes(l.id)) l.status = 'pending'; },
    rearm: async (id) => { const l = rows.get(id); if (l) l.status = 'pending'; },
    recordFileId: async (id, fileId) => { const l = rows.get(id); if (l) l.fileId = fileId; },
    fileAlreadyPosted: async () => false,
    markFailed: async (id) => { const l = rows.get(id); if (l) l.status = 'failed'; },
    delete: async (id) => void rows.delete(id),
  };
  return { store, rows };
}

test('a Teams file uploads to the channel folder and posts a properties.files message', async () => {
  const { calls, client } = fake();
  const { store, rows } = memoryStore();
  const puts: { url: string; auth: string | undefined }[] = [];
  const transport: TransportUpload = async (url, headers) => {
    puts.push({ url, auth: headers.authorization });
    return { status: 201, body: '{"id":"item-1"}' };
  };
  const directory = new TeamsDirectory();
  directory.remember(ME, 'Me');
  const ingested: Doc[] = [];
  const queue = new TeamsUploadQueue({
    store, client, transport, directory, me: ME, generateId: () => 'row-1', ingest: async (d) => void ingested.push(d),
  });

  await queue.send(RID, { uri: 'file:///tmp/a.png', name: 'a.png', type: 'image/png', size: 10 });

  // The bytes went to the channel's Graph drive folder, with the Graph bearer.
  const put = puts[0];
  assert.ok(put, 'a binary upload happened');
  assert.ok(put.url.includes('/drives/drive-1/items/folder-1:/a.png:/content'), put.url);
  assert.equal(put.auth, 'Bearer graph-fixture');
  // The message carried the file as properties.files, pointing at its SharePoint url.
  const send = calls.find((c) => c.method === 'POST' && c.url.endsWith('/messages'));
  assert.ok(send, 'a message was posted');
  const files = JSON.parse((send!.body!.properties as Doc).files as string) as Doc[];
  assert.equal(files.length, 1);
  assert.equal((files[0].fileInfo as Doc).fileUrl, WEB_URL);
  assert.equal(files[0].fileName, 'a.png');
  // The row settled (no failure left behind).
  assert.equal(rows.size, 0);
});

test('pasting the same filename twice uploads to different paths', async () => {
  const { client } = fake();
  const { store } = memoryStore();
  const puts: string[] = [];
  let row = 0;
  const queue = new TeamsUploadQueue({
    store, client, directory: new TeamsDirectory(), me: ME, generateId: () => 'row-' + ++row, ingest: async () => {},
    transport: async url => { puts.push(url); return { status: 201, body: '{"id":"item-1"}' }; },
  });
  for (const uri of ['file:///tmp/first.png', 'file:///tmp/second.png']) {
    await queue.send(RID, { uri, name: 'pasted-image.png', type: 'image/png', size: 10 });
  }
  assert.equal(puts.length, 2);
  assert.match(puts[0], /pasted-image-row-1\.png/);
  assert.match(puts[1], /pasted-image-row-2\.png/);
});

for (const mode of ['ready', 'refused', 'invalid', 'oversize', 'unavailable'] as const) {
  test(`Teams sends the file and caption once (thumbnail ${mode})`, async () => {
    const { calls, client } = fake(mode);
    const { store, rows } = memoryStore();
    const queue = new TeamsUploadQueue({
      store, client, directory: new TeamsDirectory(), me: ME, generateId: () => 'row-1', ingest: async () => {},
      transport: async () => ({ status: 201, body: '{"id":"item-1"}' }),
    });
    await queue.send(RID, { uri: 'file:///tmp/a.png', name: 'a.png', type: 'image/png', size: 10 }, 'See attachment');
    assert.equal(rows.size, 0);
    const posts = calls.filter(c => c.url.endsWith('/messages'));
    assert.equal(posts.length, 1);
    const post = posts[0].body!;
    assert.match(String(post.content), /See attachment/);
    const [file] = JSON.parse((post.properties as Doc).files as string) as Doc[];
    assert.equal(file.objectUrl, WEB_URL);
    const ams = calls.filter(c => c.url.startsWith(ROUTES.ams));
    if (mode === 'ready' || mode === 'refused') {
      const signed = calls.find(c => c.url === SIGNED)!;
      assert.equal(signed.headers.has('authorization'), false);
      const [create, put] = ams;
      assert.equal(create.method, 'POST');
      assert.deepEqual(create.body?.permissions, { [RID]: ['read'] });
      assert.equal(create.body?.sharingMode, 'Attached');
      assert.equal(create.headers.get('x-ms-migration'), 'True');
      assert.equal(create.headers.has('user-agent'), false);
      assert.equal(put.method, 'PUT');
      assert.deepEqual(new Uint8Array(put.data as ArrayBuffer), IMAGE);
      for (const call of ams) assert.equal(call.headers.get('authorization'), 'Bearer calling-fixture');
    } else {
      assert.equal(ams.length, 0);
    }
    if (mode === 'ready') {
      assert.equal(calls.filter(c => c.url.includes('/thumbnails?')).length, 2);
      const [image, download] = JSON.parse(fileAttachments(post)!) as Doc[];
      assert.equal(download.title_link, WEB_URL);
      assert.equal(image.image_url, ROUTES.ams + '/v1/objects/0-fr-preview/views/imgo');
      assert.deepEqual(image.image_dimensions, { width: 176, height: 96 });
      assert.deepEqual(post.amsreferences, ['0-fr-preview']);
      assert.deepEqual(file.filePreview, {
        previewUrl: ROUTES.ams + '/v1/objects/0-fr-preview/views/imgo', previewWidth: 176, previewHeight: 96,
      });
    } else {
      assert.equal(post.amsreferences, undefined);
      assert.equal(file.filePreview, undefined);
    }
  });
}

test('a stalled thumbnail request is cancelled and releases the file after four seconds', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const { calls, client } = fake('stalled');
  const pending = client.fileRef(RID, 'item-1');
  await new Promise(resolve => setImmediate(resolve));
  const thumbnail = calls.find(c => c.url.includes('/thumbnails?'))!;
  assert.equal(thumbnail.signal?.aborted, false);
  t.mock.timers.tick(4000);
  assert.equal((await pending).preview, undefined);
  assert.equal(thumbnail.signal?.aborted, true);
});
