/**
 * Calls to a tenant's Teams services, each with its own credential: the chat
 * service with the Skype token, the others with a bearer each. A refused
 * token is renewed once before the call fails; one service refusing its own
 * says nothing of the session. Mirrors `crates/rv-teams/src/client.rs`.
 */

import { CALL_CLIENT, RELAY_TOKENS } from './calling.ts';
import { AGGREGATOR, GRAPH, guid, PRESENCE, retryAfter, SPACES, SUBSTRATE, TEAMS_ORIGIN, TeamsError, TEMPLATES, type TeamsRoutes, type TeamsTokens } from './auth.ts';
import { oneOnOneMembers, SELF_CHAT, isTeamsImage, reactionKey, createdGroupId, peopleRequest, readPositions } from './translate.ts';
import type { NotesPage } from './notes.ts';
import { DECLINE_BODY, endpointId } from './trouter.ts';

type Doc = Record<string, unknown>;
const CLIENT_VERSION = '1415/26.10.0.0';
const CONVERSATION_PAGE = 100;
const CONVERSATION_PAGES = 10;
const FEED_PAGE = 200;
const FEED_PAGES = 5;

async function callRequest<T>(limit: number, parent: AbortSignal | undefined, run: (signal: AbortSignal) => Promise<T>): Promise<T> {
  if (parent?.aborted) throw new TeamsError('network');
  const controller = new AbortController();
  const abort = () => controller.abort();
  const cancelled = new Promise<never>((_, reject) => {
    controller.signal.addEventListener('abort', () => reject(new TeamsError('network')), { once: true });
  });
  const timer = setTimeout(abort, limit);
  parent?.addEventListener('abort', abort);
  try {
    return await Promise.race([run(controller.signal), cancelled]);
  } finally {
    clearTimeout(timer);
    parent?.removeEventListener('abort', abort);
  }
}

/** A link of Teams' calling service: https on its own hosts only, since the Skype token goes with it. */
export function callingUrl(raw: string): boolean {
  try {
    const url = new URL(raw);
    const host = url.hostname;
    return url.protocol === 'https:' && url.username === '' && (host.endsWith('.teams.microsoft.com') || host.endsWith('.skype.com'));
  } catch {
    return false;
  }
}

/** A path under a base, its opaque segments (conversation ids) percent-encoded. */
export function serviceUrl(base: string, segments: readonly string[], query = ''): string {
  const path = segments.map((s) => encodeURIComponent(s).replace(/%3A/gi, ':').replace(/%40/g, '@').replace(/%3B/gi, ';').replace(/%3D/gi, '=')).join('/');
  return `${base.replace(/\/+$/, '')}/${path}${query ? `?${query}` : ''}`;
}

const BASE64URL = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';

/** base64url of a string's UTF-8 bytes, no padding (the Graph `/shares` `u!`
 *  encoding, matching the Rust side's URL_SAFE_NO_PAD). */
export function base64Url(input: string): string {
  const bytes = new TextEncoder().encode(input);
  let out = '';
  for (let i = 0; i < bytes.length; i += 3) {
    const n = (bytes[i]! << 16) | ((bytes[i + 1] ?? 0) << 8) | (bytes[i + 2] ?? 0);
    const chars = Math.ceil((Math.min(3, bytes.length - i) * 8) / 6);
    for (let j = 0; j < chars; j++) out += BASE64URL[(n >> (18 - 6 * j)) & 63];
  }
  return out;
}

export type Answer = { status: number; body: Doc; location?: string };

type FilePreview = { object: string; url: string; width: number; height: number };

export type TeamsFileRef = { itemId: string; name: string; webUrl: string; site: string; unique: string; preview?: FilePreview };

export type TeamsClientOptions = { fetch?: typeof fetch; sleep?: (ms: number) => Promise<void>; me?: string; isChat?: (rid: string) => boolean };

/** What a listing gave, and whether that is all of it. */
export type Listing = { rows: Doc[]; complete: boolean };

const PACED_TRIES = 3;
const PACED_WAIT = 5;

/** The OneDrive folder Teams keeps a chat's files in. */
const CHAT_FILES = 'Microsoft Teams Chat Files';

export function tenantEmojis(body: Doc, ams: string) {
  const entries = new Map<string, {id: string; uri: string; name: string; extension: string; aliases: string[]}>();
  for (const category of Array.isArray(body.categories) ? body.categories : []) {
    for (const row of Array.isArray(category?.emoticons) ? category.emoticons : []) {
      if (row?.isDeleted || typeof row?.id !== 'string') continue;
      const match = /^([a-z0-9_+-]{1,128});([a-z0-9_+-]{1,128})$/i.exec(row.id);
      if (!match?.[1]) continue;
      const name = match[1];
      const uri = ams.replace(/\/$/, '') + '/v1/objects/' + match[2] + '/views/imgt2_anim';
      if (!isTeamsImage(uri) || entries.has(name) || reactionKey(name)) continue;
      const entry = {id: row.id as string, uri, name, extension: 'gif', aliases: [] as string[]};
      entries.set(name, entry);
      for (const alias of Array.isArray(row.shortcuts) ? row.shortcuts : []) {
        if (typeof alias !== 'string') continue;
        const code = alias.replace(/^:|:$/g, '');
        if (!/^[a-z0-9_+-]{1,128}$/i.test(code) || reactionKey(code) || entries.has(code)) continue;
        entries.set(code, entry);
        entry.aliases.push(code);
      }
    }
  }
  return entries;
}

export class TeamsClient {
  private customs: ReturnType<typeof tenantEmojis> = new Map();

  async customEmojis() {
    const { routes } = await this.tokens.chat();
    const body = await this.aggregatorGet(serviceUrl(routes.aggregator, ['api','v1','customemoji','metadata']));
    this.customs = tenantEmojis(body, routes.ams);
    return [...new Set(this.customs.values())];
  }

  /** My own MRI. */
  get me(): string { return this.options.me ?? ''; }

  customReaction(code: string) { return this.customs.get(code)?.id; }

  expandEmojis(html: string) {
    if (!this.customs.size || !html.includes(':')) return html;
    let skip = 0;
    return html.split(/(<[^>]+>)/).map((part) => {
      if (part.startsWith('<')) {
        if (/^<\/?(?:a|code|pre|span|blockquote)[ >]/.test(part)) skip = Math.max(0, skip + (part.startsWith('</') ? -1 : 1));
        return part;
      }
      if (skip) return part;
      return part.replace(/:([a-z0-9_+-]+):/gi, (whole, code: string) => {
        const item = this.customs.get(code);
        return item ? `<span contenteditable="false"><img itemtype="http://schema.skype.com/CustomEmoji" itemid="${item.id}" alt="${item.name}" src="${item.uri}"></span>` : whole;
      });
    }).join('');
  }

  readonly tokens: TeamsTokens;
  private readonly options: TeamsClientOptions;
  private readonly fetcher: typeof fetch;
  /** A channel's SharePoint files folder (Graph drive id, folder item id), cached per room. */
  private readonly drives = new Map<string, { drive: string; folder: string }>();

  constructor(tokens: TeamsTokens, options: TeamsClientOptions = {}) {
    this.tokens = tokens;
    this.options = options;
    this.fetcher = options.fetch ?? fetch;
  }

  routes(): Promise<TeamsRoutes> {
    return this.tokens.chat().then((c) => c.routes);
  }

  /** A conversation's URL under the chat service: `tail` after its id. */
  async conversation(rid: string, tail: readonly string[], query = ''): Promise<string> {
    const { routes } = await this.tokens.chat();
    return serviceUrl(`${routes.chat}/v1`, ['users', 'ME', 'conversations', rid, ...tail], query);
  }

  /** One request. A read, or a write that leaves the same state sent twice,
   *  waits out a throttling Microsoft says is short; a POST never does: its
   *  caller keeps the message. */
  private async exchange(url: string, init: RequestInit): Promise<Response> {
    const repeatable = ['GET', 'PUT', 'DELETE'].includes(init.method ?? 'GET');
    const pause = this.options.sleep ?? ((ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)));
    for (let tries = 0; ; tries++) {
      if (init.signal?.aborted) throw new TeamsError('network');
      const response = await this.fetcher(url, { ...init, redirect: 'error' }).catch(() => { throw new TeamsError('network'); });
      const asked = retryAfter(response);
      const throttled = response.status === 429 || (response.status === 503 && asked !== null);
      const wait = asked ?? 1;
      if (!repeatable || !throttled || tries >= PACED_TRIES || wait > PACED_WAIT) return response;
      await pause(wait * 1000);
    }
  }

  private async answer(response: Response): Promise<Answer> {
    const text = await response.text().catch(() => '');
    let parsed: Doc = {};
    try { parsed = text ? (JSON.parse(text) as Doc) : {}; } catch { parsed = {}; }
    if (response.status >= 400) throw new TeamsError(`http_${response.status}`, response.status, retryAfter(response));
    const location = response.status === 201 ? response.headers.get('location') : null;
    return { status: response.status, body: parsed, ...(location ? { location } : {}) };
  }

  private async send(url: string, header: [string, string], method: string, body?: unknown, extra: Record<string, string> = {}): Promise<Answer> {
    const kind: Record<string, string> = body !== undefined ? { 'content-type': 'application/json' } : method === 'DELETE' ? { 'content-length': '0' } : {};
    return this.answer(await this.exchange(url, {
      method,
      headers: { ...extra, [header[0]]: header[1], ...kind },
      body: body === undefined ? undefined : JSON.stringify(body),
    }));
  }

  /** Declines a ringing call through the `reject` link its ring carried, as
   *  Teams' web client does; the calling service takes the Skype token. */
  async declineCall(reject: string): Promise<void> {
    if (!callingUrl(reject)) throw new TeamsError('decline_link_invalid');
    await callRequest(15_000, undefined, async (signal) => {
      try {
        await this.withChatToken(async ({ skype }) => {
          const response = await this.exchange(reject, {
            method: 'DELETE', signal,
            headers: { 'X-Skypetoken': skype, 'content-type': 'application/json' },
            body: JSON.stringify(DECLINE_BODY),
          });
          return this.answer(response);
        });
      } catch (error) {
        if (!(error instanceof TeamsError) || ![404, 410].includes(error.status)) throw error;
      }
    });
  }

  async callingPost(url: string, chain: string, message: string, body: unknown, signal?: AbortSignal): Promise<Doc> {
    return this.calling('POST', url, chain, message, body, signal);
  }

  /** A long poll of the calling stack (the conversation's broker). */
  async callingPoll(url: string, chain: string, message: string, signal?: AbortSignal): Promise<Doc> {
    return this.calling('GET', url, chain, message, undefined, signal);
  }

  async relayTokens(signal?: AbortSignal): Promise<Doc> {
    return this.callingFetch(RELAY_TOKENS, 'GET', { 'api-version': '2' }, undefined, 15_000, signal);
  }

  async callingPut(url: string, chain: string, message: string, body: unknown, signal?: AbortSignal): Promise<void> {
    await this.calling('PUT', url, chain, message, body, signal);
  }

  private async calling(method: string, url: string, chain: string, message: string, body: unknown, signal?: AbortSignal): Promise<Doc> {
    if (!callingUrl(url)) throw new TeamsError('call_link_invalid');
    const poll = method === 'GET';
    return this.callingFetch(url, method, {
      ...(poll ? { 'x-usebatching': '1' } : {}),
      'x-microsoft-skype-chain-id': chain,
      'x-microsoft-skype-message-id': message,
      'x-microsoft-skype-client': CALL_CLIENT,
    }, body, poll ? 45_000 : 15_000, signal);
  }

  private callingFetch(url: string, method: string, headers: Record<string, string>, body: unknown, limit: number, parent?: AbortSignal): Promise<Doc> {
    return callRequest(limit, parent, async (signal) => {
      const send = async () => {
        const bearer = await this.tokens.calling();
        if (signal.aborted) throw new TeamsError('network');
        return this.fetcher(url, {
          method, signal, redirect: 'error',
          headers: {
            ...headers,
            authorization: `Bearer ${bearer}`,
            ...(body === undefined ? {} : { 'content-type': 'application/json' }),
            'x-ms-migration': 'True',
            origin: 'https://teams.cloud.microsoft',
            referer: 'https://teams.cloud.microsoft/',
          },
          ...(body === undefined ? {} : { body: JSON.stringify(body) }),
        }).catch(() => { throw new TeamsError('network'); });
      };
      const first = await send();
      const response = first.status === 401 ? await send() : first;
      return (await this.answer(response)).body;
    });
  }

  /** A chat service call. */
  async chat(method: string, url: string, body?: unknown): Promise<Answer> {
    return this.withChatToken(({ skype }) => this.send(url, ['authentication', `skypetoken=${skype}`], method, body));
  }

  private async withChatToken(send: (auth: { skype: string; routes: TeamsRoutes }) => Promise<Answer>): Promise<Answer> {
    const auth = await this.tokens.chat();
    try {
      return await send(auth);
    } catch (e) {
      if (!(e instanceof TeamsError) || e.status !== 401 || e.rejectsSession) throw e;
      this.tokens.forgetChat();
      return send(await this.tokens.chat());
    }
  }

  /** Presence for a batch of people (UPS getpresence), AAD-bearer auth. */
  async profilePhoto(id: string): Promise<{ bytes: Uint8Array; mime: string }> {
    if (!guid(id)) throw new TeamsError('photo_unknown');
    const response = await this.withBearer(GRAPH, (authorization) =>
      this.exchange(`https://graph.microsoft.com/v1.0/users/${id}/photos/96x96/$value`, { headers: { authorization } }));
    if (!response.ok || Number(response.headers.get('content-length')) > 2 * 1024 * 1024) throw new TeamsError('photo_missing');
    const bytes = new Uint8Array(await response.arrayBuffer());
    return { bytes, mime: response.headers.get('content-type')?.split(';')[0].trim().toLowerCase() ?? '' };
  }

  async getPresence(mris: string[]): Promise<Doc[]> {
    const { routes } = await this.tokens.chat();
    if (!routes.presence || mris.length === 0) return [];
    const answer = await this.bearerCall(PRESENCE, `${routes.presence}/v1/presence/getpresence/`, 'POST', mris.map((mri) => ({ mri })));
    const body = answer.body as unknown;
    if (Array.isArray(body)) return body as Doc[];
    const responses = (body as Doc).responses;
    return Array.isArray(responses) ? (responses as Doc[]) : [];
  }

  /** Sets my availability (UPS forceavailability), with the presence bearer. */
  /** Asks Unified Presence to push these people's changes to the chat
   *  registration's `unifiedPresenceService` path, as Teams' web app does. */
  async subscribePresence(trouterUri: string, registration: string, mris: string[]): Promise<void> {
    const { routes } = await this.tokens.chat();
    if (!routes.presence || mris.length === 0) return;
    const url = `${routes.presence}/v1/pubsub/subscriptions/${encodeURIComponent(registration)}`;
    await this.bearerCall(PRESENCE, url, 'POST', presenceSubscription(trouterUri, mris),
      presenceSubscriptionHeaders(registration, endpointId()));
  }

  /** Declares this connection as one of my presence endpoints, keyed by the
   *  chat registration's id and kept alive by the socket, as Teams' web app
   *  does: without it my status follows only my other clients. Away when not
   *  kept online. Mirrors `Service::announce_endpoint`. */
  async announceEndpoint(registration: string, online: boolean): Promise<void> {
    const { routes } = await this.tokens.chat();
    if (!routes.presence) return;
    const state = online ? 'Available' : 'Away';
    await this.bearerCall(PRESENCE, `${routes.presence}/v1/me/endpoints/`, 'PUT',
      { id: registration, availability: state, activity: state, activityReporting: 'Transport', deviceType: 'Mobile' });
  }

  async setPresence(availability: string): Promise<void> {
    const { routes } = await this.tokens.chat();
    if (!routes.presence) return;
    await this.bearerCall(PRESENCE, `${routes.presence}/v1/me/forceavailability/`, 'PUT', forcedAvailability(availability));
  }

  /** How far each member read `rid` (`consumptionhorizons`): each member's
   *  MRI and the last read message's arrival time. */
  async readPositions(rid: string): Promise<{ user_id: string; root_position: string }[]> {
    const { routes } = await this.tokens.chat();
    const body = (await this.chat('GET', serviceUrl(`${routes.chat}/v1`, ['threads', rid, 'consumptionhorizons']))).body;
    return readPositions(body);
  }

  async youtubeCard(rid: string, url: string, imdisplayname: string): Promise<Doc | null> {
    const { routes } = await this.tokens.chat();
    if (!routes.middleTier) return null;
    const origin = serviceUrl(routes.middleTier, ['beta', 'chats', rid, 'apps', 'chatentitlements']);
    const { body } = await this.bearerCall(SPACES, origin, 'GET');
    const appId = 'com.microsoft.teamspace.tab.youtube';
    const defs = (body.value as Doc | undefined)?.definitions;
    const app = (Array.isArray(defs) ? defs.find((d: Doc) => d?.id === appId || d?.appId === appId) : (defs as Doc)?.[appId]) as Doc | undefined;
    const bot = (app?.messageExtensions as Doc[] | undefined)?.[0]?.botId;
    if (!app || app.isBlocked === true || app.isDisabled === true || !guid(bot)) return null;
    const target = serviceUrl(routes.chat + '/v1', ['agents', '28:' + bot, 'invoke']);
    const response = await this.chat('POST', target, {
      name: 'composeExtension/queryLink', appId, value: { url }, conversation: { id: rid }, imdisplayname,
    });
    const result = response.body.composeExtension as Doc | undefined;
    const attachment = (result?.attachments as Doc[] | undefined)?.[0];
    const content = attachment?.content as Doc | undefined;
    if (result?.type !== 'result' || attachment?.contentType !== 'application/vnd.microsoft.card.adaptive'
        || content?.type !== 'AdaptiveCard' || !Array.isArray(content.body) || !content.body.length) return null;
    const appIcon = typeof app.largeImageUrl === 'string' && app.largeImageUrl.startsWith('https://') ? app.largeImageUrl : undefined;
    return { appId, appName: typeof app.name === 'string' ? app.name : 'YouTube', appIcon, contentType: attachment.contentType, content };
  }

  /** Short profiles (name, title, avatar etag) by MRI, via the middle tier with
   *  the Spaces bearer. Only directory ids are asked for, since one it does not
   *  know (a personal account, a visitor, a bot) refuses the whole batch; the
   *  people it leaves out are asked for as another organisation's. */
  async profiles(mris: string[]): Promise<Doc[]> {
    const wanted = mris.filter((mri) => mri.startsWith('8:orgid:'));
    if (wanted.length === 0) return [];
    const { routes } = await this.tokens.chat();
    if (!routes.middleTier) return [];
    const users = `${routes.middleTier}/beta/users`;
    const short = `${users}/fetchShortProfile?isMailAddress=false&enableGuest=true&canBeSmtpAddress=false&skypeTeamsInfo=true`;
    const batch = async (url: string, asked: string[]): Promise<Doc[]> => {
      const body = (await this.bearerCall(SPACES, url, 'POST', asked)).body as unknown;
      const rows = Array.isArray(body) ? body : (body as Doc).value;
      return Array.isArray(rows) ? (rows as Doc[]) : [];
    };
    const rows: Doc[] = [];
    try {
      rows.push(...await batch(short, wanted));
    } catch (e) {
      if (!(e instanceof TeamsError) || e.status !== 400) throw e;
      if (wanted.length > 1) for (const mri of wanted) rows.push(...await batch(short, [mri]).catch(() => []));
    }
    const left = wanted.filter((mri) => !rows.some((row) => row.mri === mri));
    if (left.length > 0) rows.push(...await batch(`${users}/fetchFederated`, left).catch(() => []));
    return rows;
  }

  /** The chat service's conversation document (topic, members), best effort. */
  async roomDocument(rid: string): Promise<Doc> {
    const url = await this.conversation(rid, [], 'view=msnp24Equivalent');
    return (await this.chat('GET', url)).body;
  }

  /** Creates a chat through the threads service (`POST /v1/threads`). */
  async createThread(body: unknown): Promise<void> {
    const { routes } = await this.tokens.chat();
    await this.chat('POST', serviceUrl(`${routes.chat}/v1`, ['threads']), body);
  }

  /** Creates a group chat through the threads service, as Teams' web app
   *  does: the new chat's id. */
  async createGroupChat(body: unknown): Promise<string> {
    const answer = await this.withChatToken(async ({ skype, routes }) => {
      const url = serviceUrl(routes.chat + '/v1', ['threads']);
      return this.send(url, ['authentication', 'skypetoken=' + skype], 'POST', body, {
        authorization: 'Bearer ' + await this.tokens.spaces(),
        'x-ms-client-version': CLIENT_VERSION,
        accept: 'application/json',
        origin: TEAMS_ORIGIN,
        referer: TEAMS_ORIGIN + '/',
      });
    });
    const id = createdGroupId(answer.body, answer.location);
    if (!id) throw new TeamsError('group_chat_answer', answer.status, null);
    return id;
  }

  /** Names a chat (its topic), as Teams' web app does. */
  async setTopic(rid: string, topic: string): Promise<void> {
    const { routes } = await this.tokens.chat();
    await this.chat('PUT', serviceUrl(`${routes.chat}/v1`, ['threads', rid, 'properties'], 'name=topic'), { topic });
  }

  /** A chat notes page's snapshot or operations (`opStream…`), with a SharePoint bearer for its host. */
  async notesStream(page: NotesPage, tail: string): Promise<Doc> {
    const url = `${page.host}/_api/v2.1/drives/${page.drive}/items/${page.item}/opStream${tail}`;
    return (await this.bearerCall(page.host, url, 'GET')).body;
  }

  /** Joins a notes page's Fluid session: where its delta stream listens. */
  async notesJoin(page: NotesPage): Promise<Doc> {
    const url = `${page.host}/_api/v2.1/drives/${page.drive}/items/${page.item}/opStream/joinSession`;
    return (await this.bearerCall(page.host, url, 'POST', {})).body;
  }

  /** The bearer Fluid's delta stream checks in `connect_document`. */
  notesPush(): Promise<string> {
    return this.tokens.push();
  }

  /** The room's roster, from the threads service (`GET /v1/threads/<rid>`). */
  async roster(rid: string): Promise<Doc> {
    const { routes } = await this.tokens.chat();
    const url = serviceUrl(`${routes.chat}/v1`, ['threads', rid], 'view=msnp24Equivalent&threadProperties=1');
    return (await this.chat('GET', url)).body;
  }

  /** Resolve a Teams shared file's SharePoint/OneDrive url to a directly
   *  fetchable, pre-signed url through Graph: `GET /shares/u!{base64url}/
   *  driveItem` carries `@microsoft.graph.downloadUrl`, which needs no auth.
   *  Returns the input url when the driveItem has no download url. */
  async downloadUrl(url: string): Promise<string> {
    const item = await this.graph(`https://graph.microsoft.com/v1.0/shares/u!${base64Url(url)}/driveItem`);
    const resolved = item['@microsoft.graph.downloadUrl'];
    return typeof resolved === 'string' && resolved !== '' ? resolved : url;
  }

  /** Message search through the Substrate query API, with its own bearer. */
  async search(text: string): Promise<Doc> {
    const cvid = Array.from({ length: 16 }, () => Math.floor(Math.random() * 256).toString(16).padStart(2, '0')).join('');
    const body = {
      Cvid: cvid,
      Scenario: { Name: 'teamsmessages' },
      EntityRequests: [{ EntityType: 'Message', ContentSources: ['Teams'], Query: { QueryString: text }, Size: 50 }],
    };
    const answer = await this.bearerCall(SUBSTRATE, 'https://substrate.office.com/search/api/v2/query', 'POST', body);
    return answer.body;
  }

  /** The asyncgw base Teams serves images and link previews from. */
  async ams(): Promise<string | null> {
    const { routes } = await this.tokens.chat();
    return routes.ams || null;
  }

  /** Teams' URL preview service's description of a link (title, description, thumbnail). */
  async urlInfo(url: string): Promise<Doc> {
    const ams = await this.ams();
    if (ams === null) throw new TeamsError('url_preview_unavailable');
    const target = `${ams.replace(/\/+$/, '')}/urlp/v1/url/info?url=${encodeURIComponent(url)}`;
    return (await this.withChatToken(({ skype }) => this.send(target, ['authorization', `skype_token ${skype}`], 'GET'))).body;
  }

  /** YouTube's public oEmbed description of a video (title, channel). */
  async youtubeOembed(url: string): Promise<Doc> {
    let response: Response;
    try {
      response = await this.fetcher(`https://www.youtube.com/oembed?format=json&url=${encodeURIComponent(url)}`, { redirect: 'error' });
    } catch {
      throw new TeamsError('network');
    }
    if (!response.ok) throw new TeamsError(`http_${response.status}`, response.status);
    return (await response.json()) as Doc;
  }

  async searchPeople(query: string): Promise<Doc> {
    const cvid = Array.from({ length: 16 }, () => Math.floor(Math.random() * 256).toString(16).padStart(2, '0')).join('');
    const url = 'https://substrate.office.com/search/api/v1/suggestions?scenario=peoplepicker.newChat';
    const answer = await this.bearerCall(SUBSTRATE, url, 'POST', peopleRequest(query, cvid), { 'x-client-version': 'T2.1' });
    return answer.body;
  }

  /** The conversations the chat service lists for me, newest first, walked
   *  back through `_metadata.backwardLink` on its own host, at most
   *  `CONVERSATION_PAGES` pages: the aggregator's snapshot leaves many chats
   *  out. A page refused after the first keeps those read before it. */
  async conversations(): Promise<Listing> {
    const { routes } = await this.tokens.chat();
    let url = serviceUrl(`${routes.chat}/v1`, ['users', 'ME', 'conversations'], `view=msnp24Equivalent%7CsupportsMessageProperties&pageSize=${CONVERSATION_PAGE}&startTime=1`);
    const rows: Doc[] = [];
    const seen = new Set<string>();
    for (let n = 0; n < CONVERSATION_PAGES; n++) {
      let body: Doc;
      try {
        body = (await this.chat('GET', url)).body;
      } catch (e) {
        if (n === 0) throw e;
        return { rows, complete: false };
      }
      const page = Array.isArray(body.conversations) ? (body.conversations as Doc[]) : [];
      const fresh = page.filter((c) => typeof c.id === 'string' && !seen.has(c.id) && seen.add(c.id));
      rows.push(...fresh);
      const { backwardLink, totalCount } = (body._metadata ?? {}) as Doc;
      const all = typeof totalCount === 'number' && totalCount > 0 && rows.length >= totalCount;
      const next = fresh.length === 0 || all ? null : await this.trusted(backwardLink);
      if (next === null) return { rows, complete: true };
      url = next;
    }
    return { rows, complete: false };
  }

  /** The activity feed's pages, newest first, walked back on the chat
   *  service's own host at most `FEED_PAGES` pages. */
  async activityFeed(): Promise<Doc[]> {
    const { routes } = await this.tokens.chat();
    let url: string | null = `${serviceUrl(`${routes.chat}/v1`, ['users', 'ME', 'conversations'])}/48%3Anotifications/messages?pageSize=${FEED_PAGE}&startTime=1&view=msnp24Equivalent`;
    const pages: Doc[] = [];
    for (let n = 0; n < FEED_PAGES && url !== null; n++) {
      const body = (await this.chat('GET', url)).body;
      pages.push(body);
      if (!Array.isArray(body.messages) || body.messages.length === 0) break;
      const next: string | null = await this.trusted((body._metadata as Doc | undefined)?.backwardLink);
      url = next === url ? null : next;
    }
    return pages;
  }

  /** The aggregator's list of chats and teams. */
  async snapshot(): Promise<Doc> {
    const { routes } = await this.tokens.chat();
    const url = serviceUrl(routes.aggregator, ['api', 'v2', 'teams', 'users', 'me'], 'isPrefetch=false&enableMembershipSummary=true');
    return this.aggregatorGet(url);
  }

  private async aggregatorGet(url: string): Promise<Doc> {
    return (await this.bearerCall(AGGREGATOR, url, 'GET')).body;
  }

  /** A request with `audience`'s bearer; a refused one is renewed once. */
  private async withBearer(audience: string, request: (authorization: string) => Promise<Response>): Promise<Response> {
    const bearer = await this.tokens.bearer(audience);
    const response = await request(`Bearer ${bearer}`);
    if (response.status !== 401) return response;
    this.tokens.forget(audience, bearer);
    return request(`Bearer ${await this.tokens.bearer(audience)}`);
  }

  private async bearerCall(audience: string, url: string, method: string, body?: unknown, extra: Record<string, string> = {}): Promise<Answer> {
    const kind: Record<string, string> = body !== undefined ? { 'content-type': 'application/json' } : method === 'DELETE' ? { 'content-length': '0' } : {};
    return this.answer(await this.withBearer(audience, (authorization) => this.exchange(url, {
      method,
      headers: { ...extra, authorization, ...kind },
      body: body === undefined ? undefined : JSON.stringify(body),
    })));
  }

  /** Pins or unpins a channel post through the CSA aggregator (its bearer).
   *  Channel-scoped: the post lives under its parent team. Mirrors
   *  `TeamsSync::set_pinned` on the desktop side. */
  async setPinned(team: string, channel: string, post: string, on: boolean): Promise<void> {
    const { routes } = await this.tokens.chat();
    const url = serviceUrl(routes.aggregator, ['api', 'v1', 'teams', team, 'channels', channel, 'posts', post, 'pin']);
    await this.bearerCall(AGGREGATOR, url, on ? 'POST' : 'DELETE');
  }

  /** Renames a channel as Teams' web app does: its templates service under the
   *  fabric route, addressed by the team's Graph group and the channel's
   *  Substrate group. Mirrors `TeamsSync::rename` in the desktop core. */
  async rename(group: string, substrateGroup: string, tenant: string, name: string): Promise<void> {
    const { routes } = await this.tokens.chat();
    const base = `${routes.aggregator.replace('/api/csa/', '/fabric/')}/templates`;
    const url = serviceUrl(base, ['api', 'teams', group, 'channels', `OID:${substrateGroup}@${tenant}`], 'forceSync=false');
    await this.bearerCall(TEMPLATES, url, 'PATCH', { displayName: name });
  }

  /** A Graph GET with the Graph bearer, as a document. */
  private async graph(url: string): Promise<Doc> {
    return (await this.bearerCall(GRAPH, url, 'GET')).body;
  }

  /** The Graph group id of the team a channel belongs to, by scanning my joined
   *  teams for the one whose channels include it. A chat has none. */
  async parentTeam(channel: string): Promise<string> {
    const teams = await this.graph('https://graph.microsoft.com/v1.0/me/joinedTeams?$select=id');
    for (const team of Array.isArray(teams.value) ? (teams.value as Doc[]) : []) {
      const gid = typeof team.id === 'string' ? team.id : null;
      if (!gid) continue;
      const chans = await this.graph(`https://graph.microsoft.com/v1.0/teams/${gid}/channels?$select=id`);
      if ((Array.isArray(chans.value) ? (chans.value as Doc[]) : []).some((c) => c.id === channel)) return gid;
    }
    throw new TeamsError('team_not_found');
  }

  /** (Graph drive id, folder item id) of a channel's files folder, cached per room. */
  async channelDrive(rid: string): Promise<{ drive: string; folder: string }> {
    const hit = this.drives.get(rid);
    if (hit) return hit;
    if (this.options.isChat?.(rid)) {
      const pair = await this.chatFilesFolder();
      this.drives.set(rid, pair);
      return pair;
    }
    const gid = await this.parentTeam(rid);
    const ff = await this.graph(
      `https://graph.microsoft.com/v1.0/teams/${gid}/channels/${rid}/filesFolder?$select=id,parentReference`,
    );
    const parent = ff.parentReference as Doc | undefined;
    const drive = typeof parent?.driveId === 'string' ? parent.driveId : null;
    const folder = typeof ff.id === 'string' ? ff.id : null;
    if (!drive || !folder) throw new TeamsError('files_folder');
    const pair = { drive, folder };
    this.drives.set(rid, pair);
    return pair;
  }

  /** My OneDrive's `Microsoft Teams Chat Files` folder, where Teams' own
   *  clients keep a chat's files; made when it does not exist yet. */
  private async chatFilesFolder(): Promise<{ drive: string; folder: string }> {
    const pair = (d: Doc): { drive: string; folder: string } | null => {
      const drive = (d.parentReference as Doc | undefined)?.driveId;
      return typeof drive === 'string' && typeof d.id === 'string' ? { drive, folder: d.id } : null;
    };
    const path = `https://graph.microsoft.com/v1.0/me/drive/root:/${encodeURIComponent(CHAT_FILES)}?$select=id,parentReference`;
    const found = await this.graph(path).then(pair, () => null);
    if (found) return found;
    const body = { name: CHAT_FILES, folder: {}, '@microsoft.graph.conflictBehavior': 'fail' };
    const made = await this.bearerCall(GRAPH, 'https://graph.microsoft.com/v1.0/me/drive/root/children', 'POST', body)
      .then((a) => pair(a.body), (e: unknown) => (e instanceof TeamsError && e.status === 409 ? null : Promise.reject(e)));
    const result = made ?? pair(await this.graph(path));
    if (!result) throw new TeamsError('chat_files');
    return result;
  }

  /** Grants a chat's other members read on a file in my OneDrive, as Teams'
   *  clients do, without Microsoft's invitation mail (`driveItem/invite`,
   *  verified live 2026-10-24). Mirrors `TeamsSync::share_with_chat`. */
  private async shareWithChat(rid: string, drive: string, itemId: string): Promise<void> {
    if (rid === SELF_CHAT) return;
    const members = oneOnOneMembers(rid) ?? ((await this.roster(rid)).members as Doc[] | undefined ?? []).map((m) => (typeof m.id === 'string' ? m.id : ''));
    const recipients = members
      .filter((mri) => mri.startsWith('8:orgid:') && mri.toLowerCase() !== this.options.me?.toLowerCase())
      .map((mri) => ({ objectId: mri.slice('8:orgid:'.length) }));
    if (recipients.length === 0) return;
    const invite = (asked: typeof recipients) => this.bearerCall(GRAPH, `https://graph.microsoft.com/v1.0/drives/${drive}/items/${itemId}/invite`, 'POST', {
      requireSignIn: true, sendInvitation: false, roles: ['read'], recipients: asked,
    });
    const unknown = (e: unknown) => { if (!(e instanceof TeamsError) || ![400, 403, 404].includes(e.status)) throw e; };
    try {
      await invite(recipients);
    } catch (refused) {
      unknown(refused);
      let shared = false;
      if (recipients.length > 1) for (const one of recipients) await invite([one]).then(() => { shared = true; }, unknown);
      if (!shared) throw refused;
    }
  }

  private async named(rid: string, name: string): Promise<string> {
    const { drive, folder } = await this.channelDrive(rid);
    return `https://graph.microsoft.com/v1.0/drives/${drive}/items/${folder}:/${encodeURIComponent(name)}`;
  }

  /** The Graph `/content` upload url for a new file in a room's folder, renamed when the name is taken. */
  async contentUrl(rid: string, name: string): Promise<string> {
    return `${await this.named(rid, name)}:/content?@microsoft.graph.conflictBehavior=rename`;
  }

  /** Whether the room's folder has a file of that name. */
  async fileNamed(rid: string, name: string): Promise<boolean> {
    return this.graph(`${await this.named(rid, name)}?$select=id`).then(() => true, (e: unknown) => {
      if (e instanceof TeamsError && e.status === 404) return false;
      throw e;
    });
  }

  /** Opens an upload session for a new file: the pre-signed address its pieces go to. */
  async uploadSession(rid: string, name: string): Promise<string> {
    const body = { item: { '@microsoft.graph.conflictBehavior': 'fail' } };
    const { uploadUrl } = (await this.bearerCall(GRAPH, `${await this.named(rid, name)}:/createUploadSession`, 'POST', body)).body;
    if (typeof uploadUrl !== 'string' || !uploadUrl.startsWith('https://')) throw new TeamsError('teams_upload_session', 200);
    return uploadUrl;
  }

  /** Reads or drops an upload session on its own pre-signed address: no bearer goes there. */
  async sessionCall(uploadUrl: string, method: 'GET' | 'DELETE'): Promise<Doc> {
    return (await this.answer(await this.exchange(uploadUrl, { method }))).body;
  }

  /** The uploaded file shared with its chat and read for its SharePoint ids (the message payload needs them). */
  async fileRef(rid: string, itemId: string): Promise<TeamsFileRef> {
    const { drive } = await this.channelDrive(rid);
    if (this.options.isChat?.(rid)) await this.shareWithChat(rid, drive, itemId);
    const item = await this.graph(`https://graph.microsoft.com/v1.0/drives/${drive}/items/${itemId}?$select=id,name,webUrl,sharepointIds`);
    const sp = item.sharepointIds as Doc | undefined;
    const text = (o: Doc | undefined, k: string): string => (typeof o?.[k] === 'string' ? (o[k] as string) : '');
    const preview = await this.filePreview(rid, drive, itemId);
    return { itemId, name: text(item, 'name'), webUrl: text(item, 'webUrl'), site: text(sp, 'siteUrl'), unique: text(sp, 'listItemUniqueId'), ...(preview && { preview }) };
  }

  private async filePreview(rid: string, drive: string, item: string): Promise<FilePreview | undefined> {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const deadline = new Promise<undefined>((resolve) => {
      timer = setTimeout(() => { controller.abort(); resolve(undefined); }, 4000);
    });
    try {
      return await Promise.race([this.uploadPreview(rid, drive, item, controller.signal), deadline]);
    } catch {
      return undefined;
    } finally {
      clearTimeout(timer);
    }
  }

  private async uploadPreview(rid: string, drive: string, item: string, signal: AbortSignal): Promise<FilePreview | undefined> {
    const ams = (await this.ams())?.replace(/\/+$/, '');
    if (!ams || signal.aborted) return;
    const url = `${GRAPH}/v1.0/drives/${drive}/items/${item}/thumbnails?select=medium`;
    const list = async () => {
      const response = await this.withBearer(GRAPH, authorization => this.exchange(url, { headers: { authorization }, signal }));
      if (!response.ok) return;
      return (await response.json() as { value?: { medium?: { url: string; width: number; height: number } }[] }).value;
    };
    let thumbnails = await list();
    if (thumbnails?.length === 0) {
      await new Promise(resolve => setTimeout(resolve, 400));
      thumbnails = await list();
    }
    const thumb = thumbnails?.[0]?.medium;
    if (!thumb || ![thumb.width, thumb.height].every(n => Number.isInteger(n) && n > 0 && n <= 1024)) return;
    if (new URL(thumb.url).protocol !== 'https:' || signal.aborted) return;
    const response = await this.fetcher(thumb.url, { redirect: 'error', credentials: 'omit', signal });
    const limit = 512 * 1024;
    if (!response.ok || Number(response.headers.get('content-length')) > limit) return;
    const bytes = await response.arrayBuffer();
    if (bytes.byteLength > limit || signal.aborted) return;
    const data = new Uint8Array(bytes);
    const jpeg = data[0] === 255 && data[1] === 216 && data[2] === 255;
    if (!jpeg && ![137, 80, 78, 71, 13, 10, 26, 10].every((b, i) => data[i] === b)) return;
    const audience = 'https://ic3.teams.office.com';
    const created = await this.withBearer(audience, authorization => this.exchange(`${ams}/v1/objects/`, {
      method: 'POST', signal,
      headers: {
        authorization, 'content-type': 'application/json', 'x-ams-post-sharing-mode': 'Attached',
        'x-ms-client-version': '1415/26100212011', 'x-ms-migration': 'True',
        origin: 'https://teams.cloud.microsoft', referer: 'https://teams.cloud.microsoft/',
      },
      body: JSON.stringify({
        type: 'pish/image', permissions: { [rid]: ['read'] }, sharingMode: 'Attached',
        filename: jpeg ? 'preview.jpg' : 'preview.png',
      }),
    }));
    if (!created.ok) return;
    const { id } = await created.json() as Doc;
    if (typeof id !== 'string' || !/^[a-zA-Z0-9_-]+$/.test(id) || signal.aborted) return;
    const base = `${ams}/v1/objects/${id}`;
    const uploaded = await this.withBearer(audience, authorization => this.exchange(`${base}/content/imgpsh`, {
      method: 'PUT', headers: { authorization, 'content-type': 'application/octet-stream' }, body: bytes, signal,
    }));
    if (uploaded.ok) return { object: id, url: `${base}/views/imgo`, width: thumb.width, height: thumb.height };
  }

  /** A backward link is followed only on the chat service's own host. */
  async trusted(link: unknown): Promise<string | null> {
    if (typeof link !== 'string') return null;
    const { routes } = await this.tokens.chat();
    let url: URL, base: URL;
    try { url = new URL(link); base = new URL(routes.chat); } catch { return null; }
    return url.protocol === base.protocol && url.host === base.host && url.pathname.startsWith(base.pathname) ? url.href : null;
  }
}

/** The presence subscription request for `mris`, pushed to `trouterUri`. */
/** The headers Unified Presence demands on a subscription since December 2026 (each missing one answers 400 `Missing mandatory header`). */
/** The body that sets my availability: Teams answers 200 to Offline alone and ignores it. */
export function forcedAvailability(availability: string): Doc {
  return availability === 'Offline' ? { availability, activity: 'OffWork' } : { availability };
}

export function presenceSubscriptionHeaders(registration: string, correlation: string): Record<string, string> {
  return {
    'x-ms-client-user-agent': 'Teams-V2-Web',
    'x-ms-client-version': CLIENT_VERSION,
    'x-ms-correlation-id': correlation,
    'x-ms-endpoint-id': registration,
  };
}

export function presenceSubscription(trouterUri: string, mris: readonly string[]): Doc {
  return { trouterUri, shouldPurgePreviousSubscriptions: false, subscriptionsToAdd: mris.map((mri) => ({ mri, source: 'ups' })), subscriptionsToRemove: [] };
}
