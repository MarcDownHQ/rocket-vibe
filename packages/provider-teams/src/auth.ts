/**
 * A Teams account: signed in with a Microsoft device code as the Teams
 * desktop app's public client, kept by its refresh token, which Microsoft
 * rotates on every refresh. Access and Skype tokens live in memory only.
 * Mirrors `crates/rv-teams/src/auth.rs`.
 */

import type { Session } from '@rocket-vibe/provider-api/session';

/** The Teams desktop and mobile app: a public client, so a device code completes. */
export const TEAMS_CLIENT_ID = '1fec8e78-bce4-4aaf-ab1b-5451cc387264';
const LOGIN = 'https://login.microsoftonline.com';
export const SPACES = 'https://api.spaces.skype.com';
export const PRESENCE = 'https://presence.teams.microsoft.com';
export const SUBSTRATE = 'https://substrate.office.com';
export const AGGREGATOR = 'https://chatsvcagg.teams.microsoft.com';
export const GRAPH = 'https://graph.microsoft.com';
/** Teams' templates service, which renames a channel (verified 2026-10-23). */
export const TEMPLATES = 'https://templates.teams.microsoft.com';
/** OneDrive's push channel: Fluid's delta stream for pages in SharePoint. */
const PUSH = 'https://pushchannel.1drv.ms';
const AUTHZ = 'https://teams.microsoft.com/api/authsvc/v1.0/authz';
/** The `baseUrl` of every Teams account: its services live behind routes discovered per tenant. */
export const TEAMS_ORIGIN = 'https://teams.microsoft.com';
const MARGIN_MS = 5 * 60_000;

export class TeamsError extends Error {
  readonly code: string;
  readonly status: number;
  readonly retryAfter: number | null;
  /** Only the sign-in's own audience refused, or authz refusing its fresh token, ends the session. */
  readonly rejectsSession: boolean;
  constructor(code: string, status = 0, retryAfter: number | null = null, details: { said?: string; rejectsSession?: boolean } = {}) {
    super(`Teams: ${code}${details.said ? ` (${details.said})` : ''}`);
    this.code = code;
    this.status = status;
    this.retryAfter = retryAfter;
    this.rejectsSession = details.rejectsSession ?? false;
  }
  /** Teams put the call off, or could not take it now: worth asking again. */
  get passing(): boolean {
    return this.status === 0 && this.code === 'network' || this.status === 429 || this.status >= 500;
  }
}

/** The seconds a refusal asks to wait. */
export function retryAfter(response: Response): number | null {
  const seconds = Number(response.headers.get('retry-after'));
  return Number.isFinite(seconds) && seconds > 0 ? seconds : null;
}

const sleep = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

export type TeamsOptions = {
  fetch?: typeof fetch;
  onSkype?: (skype: string, routes: TeamsRoutes) => void;
  /** The account's sign-in is over. */
  onRefused?: () => void;
  sleep?: (ms: number) => Promise<void>;
};

export function guid(s: unknown): s is string {
  return typeof s === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(s);
}

async function form(url: string, fields: Record<string, string>, fetcher: typeof fetch): Promise<Record<string, unknown>> {
  let response: Response;
  try {
    response = await fetcher(url, { method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded' }, body: new URLSearchParams(fields).toString() });
  } catch {
    throw new TeamsError('network');
  }
  if (response.status === 429 || response.status >= 500) throw new TeamsError('server', response.status, retryAfter(response));
  try {
    return (await response.json()) as Record<string, unknown>;
  } catch {
    throw new TeamsError('invalid_answer', response.status);
  }
}

/** The claims of an id token Microsoft just handed us over TLS: read, not verified. */
export function idClaims(idToken: unknown): Record<string, unknown> | null {
  if (typeof idToken !== 'string') return null;
  const part = idToken.split('.')[1];
  if (!part) return null;
  try {
    const padded = part.replace(/-/g, '+').replace(/_/g, '/').padEnd(Math.ceil(part.length / 4) * 4, '=');
    return JSON.parse(globalThis.atob(padded)) as Record<string, unknown>;
  } catch {
    return null;
  }
}

export type DeviceCode = { userCode: string; verificationUri: string; expiresIn: number; interval: number; deviceCode: string };

export async function deviceCode(options: TeamsOptions = {}): Promise<DeviceCode> {
  const body = await form(`${LOGIN}/organizations/oauth2/v2.0/devicecode`, { client_id: TEAMS_CLIENT_ID, scope: `${SPACES}/.default openid profile offline_access` }, options.fetch ?? fetch);
  const text = (key: string) => (typeof body[key] === 'string' && body[key] !== '' ? (body[key] as string) : null);
  const userCode = text('user_code'), code = text('device_code'), uri = text('verification_uri');
  if (!userCode || !code || !uri?.startsWith('https://')) throw new TeamsError('device_code');
  return {
    userCode,
    deviceCode: code,
    verificationUri: uri,
    expiresIn: typeof body.expires_in === 'number' ? body.expires_in : 900,
    interval: Math.min(60, Math.max(1, typeof body.interval === 'number' ? body.interval : 5)),
  };
}

/** Waits until the code is approved, refused or expired; `cancelled` ends it early. */
export async function approved(code: DeviceCode, cancelled: () => boolean, options: TeamsOptions = {}): Promise<Session> {
  const fetcher = options.fetch ?? fetch;
  const pause = options.sleep ?? sleep;
  const deadline = Date.now() + code.expiresIn * 1000;
  let interval = code.interval;
  while (Date.now() < deadline) {
    await pause(interval * 1000);
    if (cancelled()) throw new TeamsError('cancelled');
    let body: Record<string, unknown>;
    try {
      body = await form(`${LOGIN}/organizations/oauth2/v2.0/token`, {
        client_id: TEAMS_CLIENT_ID,
        grant_type: 'urn:ietf:params:oauth:grant-type:device_code',
        device_code: code.deviceCode,
      }, fetcher);
    } catch (e) {
      interval = Math.max(interval + 5, (e as TeamsError).retryAfter ?? 0);
      continue;
    }
    switch (body.error) {
      case 'authorization_pending': continue;
      case 'slow_down': interval += 5; continue;
      case 'authorization_declined': throw new TeamsError('declined');
      case 'expired_token': throw new TeamsError('expired');
      case undefined: return signedIn(body, options);
      default: throw new TeamsError(String(body.error));
    }
  }
  throw new TeamsError('expired');
}

const PROOF_TRIES = 3;

async function signedIn(body: Record<string, unknown>, options: TeamsOptions): Promise<Session> {
  const claims = idClaims(body.id_token);
  const refresh = typeof body.refresh_token === 'string' ? body.refresh_token : '';
  if (!claims || refresh === '' || !guid(claims.tid) || !guid(claims.oid)) throw new TeamsError('id_token');
  const name = typeof claims.name === 'string' && claims.name ? claims.name
    : typeof claims.preferred_username === 'string' && claims.preferred_username ? claims.preferred_username : claims.oid;
  const session: Session = {
    baseUrl: TEAMS_ORIGIN,
    authToken: '',
    userId: `8:orgid:${claims.oid}`,
    username: name,
    kind: 'teams',
    siteUrl: null,
    teamsTenantId: claims.tid,
    teamsRefresh: refresh,
  };
  const tokens = new TeamsTokens(session, options);
  for (let tries = 1; ; tries++) {
    try {
      await tokens.chat();
      return tokens.current;
    } catch (e) {
      if (tries === PROOF_TRIES || !(e instanceof TeamsError) || !e.passing) throw e;
      await (options.sleep ?? sleep)(Math.min(10, e.retryAfter ?? 2) * 1000);
    }
  }
}

/** A stored Teams session, refused unless every field is one Microsoft could have given. */
export function validTeamsSession(session: Session): boolean {
  return session.baseUrl === TEAMS_ORIGIN && guid(session.teamsTenantId) && typeof session.teamsRefresh === 'string'
    && session.teamsRefresh !== '' && guid(session.userId.replace(/^8:orgid:/, '')) && session.userId.startsWith('8:orgid:');
}

let sink: ((session: Session) => void) | null = null;
/** Where a rotated refresh token is saved: the app's secure store, set once. */
export function setTeamsCredentialSink(fn: (session: Session) => void): void {
  sink = fn;
}

/** The routes authz hands a tenant; only `https` Teams and Trouter hosts are kept. */
export type TeamsRoutes = { chat: string; aggregator: string; trouter: string; registrar: string; ams: string; middleTier: string; presence: string; search: string };

function onHosts(raw: unknown, suffixes: readonly string[]): string | null {
  if (typeof raw !== 'string') return null;
  let url: URL;
  try { url = new URL(raw); } catch { return null; }
  const host = url.hostname.toLowerCase();
  const ok = url.protocol === 'https:' && !url.username && !url.password && !url.search && !url.hash
    && suffixes.some((s) => host === s.slice(1) || host.endsWith(s));
  return ok ? raw.replace(/\/+$/, '') : null;
}

const TEAMS_HOSTS = ['.teams.microsoft.com', '.teams.cloud.microsoft'] as const;

export function discoverRoutes(body: Record<string, unknown>): TeamsRoutes | null {
  const gtms = (body.regionGtms ?? {}) as Record<string, unknown>;
  const chat = onHosts(gtms.chatServiceAfd, TEAMS_HOSTS), aggregator = onHosts(gtms.chatSvcAggAfd, TEAMS_HOSTS);
  if (!chat || !aggregator) return null;
  return {
    chat,
    aggregator,
    trouter: onHosts(gtms.calling_trouterUrl, ['.trouter.teams.microsoft.com']) ?? '',
    registrar: onHosts(gtms.calling_registrarUrl, TEAMS_HOSTS) ?? '',
    ams: onHosts(gtms.ams, ['.asyncgw.teams.microsoft.com', '.teams.microsoft.com']) ?? '',
    middleTier: onHosts(gtms.middleTier, TEAMS_HOSTS) ?? '',
    presence: onHosts(gtms.unifiedPresence, TEAMS_HOSTS) ?? '',
    search: onHosts(gtms.search, ['.asyncgw.teams.microsoft.com', '.teams.microsoft.com']) ?? '',
  };
}

type Lease = { value: string; until: number };
const fresh = (lease: Lease | null) => (lease && Date.now() + MARGIN_MS < lease.until ? lease.value : null);

/** An account's live tokens, refreshed from the refresh token near their end. */
export class TeamsTokens {
  private session: Session;
  private readonly fetcher: typeof fetch;
  private skypeLease: Lease | null = null;
  /** The bearers held, by audience. */
  private readonly bearers = new Map<string, Lease>();
  private routesHeld: TeamsRoutes | null = null;
  private pending = new Map<string, Promise<Lease>>();
  private signing: Promise<{ skype: string; routes: TeamsRoutes }> | null = null;
  private readonly onSkype: TeamsOptions['onSkype'];
  private readonly onRefused: TeamsOptions['onRefused'];

  constructor(session: Session, options: TeamsOptions = {}) {
    if (session.kind !== 'teams' || !session.teamsTenantId || !session.teamsRefresh) throw new TeamsError('not_teams');
    this.session = session;
    this.fetcher = options.fetch ?? fetch;
    this.onSkype = options.onSkype;
    this.onRefused = options.onRefused;
  }

  /** Tokens already held, for a test server: they never refresh. */
  static preset(session: Session, routes: TeamsRoutes, skype: string, aggregator: string, options: TeamsOptions = {}): TeamsTokens {
    const tokens = new TeamsTokens(session, options);
    const far = Date.now() + 365 * 86_400_000;
    tokens.routesHeld = routes;
    tokens.skypeLease = { value: skype, until: far };
    for (const audience of [AGGREGATOR, SPACES]) tokens.bearers.set(audience, { value: aggregator, until: far });
    return tokens;
  }

  get current(): Session {
    return this.session;
  }

  private refuse(code: string): TeamsError {
    this.onRefused?.();
    return new TeamsError(code, 401, null, { rejectsSession: true });
  }

  private access(audience: string): Promise<Lease> {
    const running = this.pending.get(audience);
    if (running) return running;
    const work = (async () => {
      const body = await form(`${LOGIN}/${this.session.teamsTenantId}/oauth2/v2.0/token`, {
        client_id: TEAMS_CLIENT_ID,
        grant_type: 'refresh_token',
        refresh_token: this.session.teamsRefresh ?? '',
        scope: `${audience}/.default openid profile offline_access`,
      }, this.fetcher);
      if (typeof body.error === 'string') {
        const dead = ['invalid_grant', 'interaction_required', 'invalid_client'].includes(body.error);
        throw dead && audience === SPACES ? this.refuse(body.error) : new TeamsError(body.error, 400);
      }
      if (typeof body.access_token !== 'string' || body.access_token === '') throw new TeamsError('access_token');
      if (typeof body.refresh_token === 'string' && body.refresh_token !== '' && body.refresh_token !== this.session.teamsRefresh) {
        this.session = { ...this.session, teamsRefresh: body.refresh_token };
        sink?.(this.session);
      }
      const seconds = typeof body.expires_in === 'number' ? body.expires_in : 3600;
      return { value: body.access_token, until: Date.now() + seconds * 1000 };
    })().finally(() => this.pending.delete(audience));
    this.pending.set(audience, work);
    return work;
  }

  /** The bearer held for `audience`, or a new one. */
  async bearer(audience: string): Promise<string> {
    const held = fresh(this.bearers.get(audience) ?? null);
    if (held) return held;
    const lease = await this.access(audience);
    this.bearers.set(audience, lease);
    return lease.value;
  }

  /** Drops the bearer a service refused, unless another call renewed it already. */
  forget(audience: string, refused: string): void {
    if (this.bearers.get(audience)?.value === refused) this.bearers.delete(audience);
  }

  aggregator(): Promise<string> {
    return this.bearer(AGGREGATOR);
  }

  /** The Spaces bearer: authz and the middle tier's profiles. */
  spaces(): Promise<string> {
    return this.bearer(SPACES);
  }

  /** The presence bearer: the Unified Presence Service wants an AAD token for
   *  its own scope, not the skypetoken (probed live 2026-10-22). */
  presence(): Promise<string> {
    return this.bearer(PRESENCE);
  }

  /** The calling stack's bearer (cc, conv, broker, epconv). */
  async calling(): Promise<string> {
    return (await this.access('https://ic3.teams.office.com')).value;
  }

  /** The Microsoft Graph bearer, for file download (SharePoint/OneDrive drive
   *  items). Minted from the same refresh token through the Teams first-party
   *  client's pre-consent; carries Files.ReadWrite.All but not Chat.*. */
  graph(): Promise<string> {
    return this.bearer(GRAPH);
  }

  /** The bearer of OneDrive's push channel, which Fluid's delta stream checks for a notes page. */
  push(): Promise<string> {
    return this.bearer(PUSH);
  }

  private authz(spaces: string): Promise<Response> {
    return this.fetcher(AUTHZ, { method: 'POST', headers: { authorization: `Bearer ${spaces}`, 'content-length': '0' } })
      .catch(() => { throw new TeamsError('network'); });
  }

  /** The Skype token and the tenant's routes, from authz. */
  chat(): Promise<{ skype: string; routes: TeamsRoutes }> {
    const held = fresh(this.skypeLease);
    if (held && this.routesHeld) return Promise.resolve({ skype: held, routes: this.routesHeld });
    this.signing ??= this.sign().finally(() => { this.signing = null; });
    return this.signing;
  }

  private async sign(): Promise<{ skype: string; routes: TeamsRoutes }> {
    const spaces = await this.spaces();
    let response = await this.authz(spaces);
    if (response.status === 401) {
      this.forget(SPACES, spaces);
      response = await this.authz(await this.spaces());
      if (response.status === 401) throw this.refuse('authz');
    }
    const body = (await response.json().catch(() => ({}))) as Record<string, unknown>;
    if (response.status >= 400) {
      const text = (key: string) => (typeof body[key] === 'string' && body[key] !== '' ? (body[key] as string) : undefined);
      throw new TeamsError(text('errorCode') ?? 'authz', response.status, retryAfter(response), { said: text('message') });
    }
    const tokens = (body.tokens ?? {}) as Record<string, unknown>;
    const routes = discoverRoutes(body);
    if (typeof tokens.skypeToken !== 'string' || tokens.skypeToken === '' || !routes) throw new TeamsError('authz', response.status);
    const seconds = typeof tokens.expiresIn === 'number' ? tokens.expiresIn : 3600;
    this.skypeLease = { value: tokens.skypeToken, until: Date.now() + seconds * 1000 };
    this.routesHeld = routes;
    this.onSkype?.(tokens.skypeToken, routes);
    return { skype: tokens.skypeToken, routes };
  }

  /** Drops the Skype token a service refused, unless another call renewed it already. */
  forgetSkype(refused: string): void {
    if (this.skypeLease?.value === refused) this.skypeLease = null;
  }

  forgetChat(): void {
    this.skypeLease = null;
    this.bearers.delete(SPACES);
  }
}

/** Proves a stored account still signs in; answers it with its newest refresh token. */
export async function resumeTeams(session: Session, options: TeamsOptions = {}): Promise<Session> {
  if (!validTeamsSession(session)) throw new TeamsError('invalid_session', 401, null, { rejectsSession: true });
  const tokens = new TeamsTokens(session, options);
  await tokens.chat();
  return tokens.current;
}
