import assert from 'node:assert/strict';
import { test } from 'node:test';

import type { Session } from '@rocket-vibe/provider-api/session';
import { TeamsTokens, type TeamsRoutes } from './auth.ts';
import { TeamsClient } from './client.ts';
import { TeamsRooms, TeamsSync, TeamsTranslator, historyMessages } from './sync.ts';
import { TeamsDirectory } from './translate.ts';

type Doc = Record<string, unknown>;

const ME = '8:orgid:me';
const RID = '19:c@thread.v2';
const CHAT = 'https://emea.ng.msg.teams.microsoft.com';
const ROUTES = {
  chat: CHAT, aggregator: 'https://teams.microsoft.com/api/csa/emea', trouter: 'https://go.trouter.teams.microsoft.com',
  registrar: 'https://teams.microsoft.com/registrar/prod', ams: 'https://eu-api.asm.skype.com', middleTier: 'https://teams.microsoft.com/api/mt/emea',
  presence: 'https://presence.teams.microsoft.com', search: 'https://fr-prod.asyncgw.teams.microsoft.com',
} as TeamsRoutes;
const SESSION = { baseUrl: 'https://teams.microsoft.com', authToken: 'fixture', userId: ME, username: 'Me', kind: 'teams', siteUrl: null, teamsTenantId: 'tenant', teamsRefresh: 'fixture-refresh' } as Session;

function fake(route: (url: string) => unknown) {
  const urls: string[] = [];
  const fetcher = (async (input: RequestInfo | URL) => {
    urls.push(String(input));
    return new Response(JSON.stringify(route(String(input))), { status: 200 });
  }) as typeof fetch;
  return { urls, client: new TeamsClient(TeamsTokens.preset(SESSION, ROUTES, 'skype-fixture', 'bearer-fixture', { fetch: fetcher }), { fetch: fetcher }) };
}

const message = (id: string, extra: Doc = {}): Doc => ({
  id, messagetype: 'RichText/Html', contenttype: 'text', content: '<p>hi</p>', imdisplayname: 'Ada',
  from: `${CHAT}/v1/users/ME/contacts/8:orgid:ada`, originalarrivaltime: new Date(Number(id)).toISOString(), ...extra,
});

test('the export follows the backward links to the first message, deleted messages kept as such', async () => {
  const older = `${CHAT}/v1/users/ME/conversations/${encodeURIComponent(RID)}/messages?syncState=older`;
  const { urls, client } = fake((url) => url === older
    ? { messages: [message('2800')], _metadata: { backwardLink: `${older}2` } }
    : url === `${older}2` ? { messages: [] } : { messages: [message('3000'), message('2900', { content: '', properties: { deletetime: 2950 } })], _metadata: { backwardLink: older } });
  const sync = new TeamsSync(client, new TeamsRooms());
  const translator = new TeamsTranslator(new TeamsDirectory(), ME);
  const first = await sync.exportPage(RID, null);
  assert.deepEqual(historyMessages(translator, first.messages).map((m) => [m.id.split('/').at(-1), m.deleted]), [['3000', false], ['2900', true]]);
  assert.equal(first.next, older);
  assert.match(urls[0]!, /pageSize=200/);
  const second = await sync.exportPage(RID, first.next);
  assert.equal(second.next, `${older}2`);
  const last = await sync.exportPage(RID, second.next);
  assert.deepEqual([last.messages, last.next], [[], null]);
});
