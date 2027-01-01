/**
 * The accounts received with the app closed (Android, chosen per account):
 * Slack, Mattermost, kChat and Teams send this app no push, so only a live
 * connection brings their messages. The foreground service of
 * `modules/background` runs this as a headless task, which keeps JavaScript's
 * timers going; it lasts until no account is chosen any more. The account on
 * screen is left to `ui/sync.tsx` while the app is in front.
 */

import * as Crypto from 'expo-crypto';
import * as Notifications from 'expo-notifications';
import { AppState } from 'react-native';

import { openDatabase } from '../db/client.ts';
import { migrateDatabase } from '../db/migrate.ts';
import { createStore } from '../db/store.ts';
import type { Session } from '../lib/auth.ts';
import { BackgroundNotices, noticeText, type Notice, type RoomState } from '../lib/backgroundNotices.ts';
import { setUpConnection } from '../lib/connectionSetup.ts';
import { mentionOf, textPreview } from '../lib/markdown.ts';
import { roomNoticeId } from '../lib/notificationId.ts';
import { idFromBytes } from '../lib/outbox.ts';
import type { Provider, Translator } from '../lib/provider.ts';
import { stripQuotePrefix } from '../lib/quote.ts';
import { Reconnector } from '../lib/reconnect.ts';
import { readSession } from '../lib/sessionStore.ts';
import { clientForSession, sessionRejected } from '../lib/sessionTransport.ts';
import { SyncEngine } from '../lib/sync.ts';
import { Background } from '../modules/background/index.ts';
import { createProvider } from '../providers/index.ts';
import type { LocalMessage } from '@rocket-vibe/provider-api/rows';
import { mentionToken } from '@rocket-vibe/provider-teams/translate';
import { disabledServers } from './disabledServerStore.ts';
import { translateCurrent } from './i18n.ts';
import { onShownAccountChange, shownAccount } from './shownAccount.ts';
import { teamsRings } from './teamsRings.ts';
import './teamsCredentials.ts';

/** A burst, and the unread count that follows a message, are read together. */
const SETTLE_MS = 700;
const CHANNEL = 'default';

const ROOMS = `
SELECT r.rid, r.type, COALESCE(r.display_name, r.name, r.rid) AS title, r.dm_other_uid AS peer,
       r.last_message AS lastMessage, r.last_message_ts AS lastMessageTs, s.unread, s.mentions, s.alert
FROM subscriptions s JOIN rooms r ON r.rid = s.rid
WHERE s.open = 1`;
const MESSAGES_AFTER = `
SELECT id, rid, text, ts, author_id AS authorId, author_name AS authorName, author_alias AS authorAlias,
       system_type AS systemType, edited_at AS editedAt, attachments
FROM messages WHERE rid = ? AND ts > ? ORDER BY ts DESC LIMIT 50`;

type RoomRow = Omit<RoomState, 'alert'> & { alert: number; peer: string | null };

function observed(translator: Translator, seen: (message: LocalMessage) => void): Translator {
  return {
    toMessage: (raw) => translator.toMessage(raw),
    toRoom: (raw) => translator.toRoom(raw),
    toSubscription: (raw) => translator.toSubscription(raw),
    translateEvent: (event) => {
      const translation = translator.translateEvent(event);
      if (translation.kind === 'change' && translation.change.type === 'message') seen(translation.change.doc);
      return translation;
    },
  };
}

class Watcher {
  private stopped = false;
  private provider: Provider | null = null;
  private reconnector: Reconnector | null = null;
  private heard: LocalMessage[] = [];
  private timer: ReturnType<typeof setTimeout> | null = null;
  private looking: Promise<void> = Promise.resolve();
  readonly session: Session;

  constructor(session: Session) {
    this.session = session;
  }

  async start(): Promise<void> {
    const { baseUrl, userId } = this.session;
    await migrateDatabase(baseUrl, userId);
    if (this.stopped) return;
    const { raw, writeQueue } = openDatabase(baseUrl, userId);
    const client = clientForSession(this.session, () => this.stop());
    const provider = createProvider(this.session, client, () => idFromBytes(Crypto.getRandomBytes(12)));
    this.provider = provider;
    provider.keepOnline?.set(false);
    const isDiscarded = () => this.stopped;
    const engine = new SyncEngine(createStore(raw, writeQueue), observed(provider.translator, (m) => this.heard.push(m)));

    const rooms = async (): Promise<RoomState[]> => {
      const names = provider.displayNames?.names();
      return (await raw.getAllAsync<RoomRow>(ROOMS)).map(({ peer, alert, ...room }) => ({
        ...room, alert: alert !== 0, title: (room.type === 'd' && peer !== null ? names?.get(peer) : undefined) ?? room.title,
      }));
    };
    const token = this.session.kind === 'teams' ? mentionToken(userId) : null;
    const notices = new BackgroundNotices({
      me: userId,
      namesMe: token === null ? undefined : (m) => m.text?.includes(`@${token}`) === true,
      read: async (room, since) => {
        await provider.loadHistory(engine, room.rid, room.type);
        return raw.getAllAsync<LocalMessage>(MESSAGES_AFTER, [room.rid, since]);
      },
    });
    const look = (): Promise<void> => {
      this.looking = this.looking.then(async () => {
        if (this.stopped) return;
        const heard = this.heard.splice(0);
        for (const notice of await notices.look(await rooms(), heard)) {
          if (!this.stopped) await this.post(notice, provider);
        }
      }).catch(() => {});
      return this.looking;
    };
    const soon = () => {
      if (this.timer !== null) clearTimeout(this.timer);
      this.timer = setTimeout(() => { this.timer = null; void look(); }, SETTLE_MS);
    };
    notices.begin(await rooms());
    if (this.stopped) return;

    provider.listener.onEvent((event) => {
      if (this.stopped) return;
      Background?.stayAwake();
      teamsRings.receive(provider, event);
      engine.apply(event).catch(() => {}).finally(soon);
      const stale = provider.staleRoom?.(event) ?? null;
      if (stale !== null) provider.catchUpRoom(engine, stale, isDiscarded).catch(() => {}).finally(soon);
    });
    for (const [name, key] of provider.initialSubscriptions()) provider.listener.subscribe(name, key);
    const reconnector = new Reconnector({
      connect: async () => {
        if (this.stopped) return;
        try {
          await setUpConnection({
            streamAlreadyActive: () => provider.listener.state === 'authenticated',
            openStream: () => provider.listener.state === 'closed' ? provider.listener.connect(this.session.authToken) : Promise.resolve(),
            streamArmed: () => provider.listener.armedSubscriptions(),
            catchUp: () => provider.catchUpGlobal(engine, isDiscarded),
            then: soon,
            isDiscarded,
          });
        } catch (error) {
          if (sessionRejected(error)) return this.stop();
          throw error;
        }
        soon();
      },
      maxDelayMs: 5 * 60_000,
    });
    this.reconnector = reconnector;
    provider.listener.onLoss(() => reconnector.trigger());
    reconnector.trigger();
  }

  get isStopped(): boolean {
    return this.stopped;
  }

  /** The network came back, or a quarter of an hour passed: is the connection still there? */
  check(): void {
    if (this.stopped || this.provider === null || this.reconnector === null) return;
    if (this.provider.listener.state !== 'closed') void this.provider.listener.checkAlive().catch(() => {});
    this.reconnector.resume();
    this.reconnector.trigger();
  }

  stop(handoff = false): void {
    if (this.stopped) return;
    this.stopped = true;
    if (!handoff && this.provider) teamsRings.forget(this.provider);
    if (this.timer !== null) clearTimeout(this.timer);
    this.reconnector?.stop();
    this.provider?.listener.close();
    this.provider?.listener.reset();
  }

  private async post(notice: Notice, provider: Provider): Promise<void> {
    const identifier = roomNoticeId(this.session.baseUrl, notice.rid);
    if (notice.kind === 'withdraw') return Notifications.dismissNotificationAsync(identifier);
    const names = provider.displayNames?.mentions?.() ?? new Map<string, string>();
    const spell = (text: string) =>
      textPreview(stripQuotePrefix(text)).replace(/@([\w.-]+)/g, (_, name: string) => mentionOf(name, names).label);
    const text = noticeText(notice.message, notice.preview, spell) ?? translateCurrent('background.newMessage');
    const author = notice.author === null ? null : provider.displayNames?.names().get(notice.message?.authorId ?? '') ?? notice.author;
    await Notifications.scheduleNotificationAsync({
      identifier,
      content: {
        title: notice.count > 1 ? translateCurrent('background.title', { room: notice.title, n: notice.count }) : notice.title,
        body: author === null || author === notice.title ? text : `${author}: ${text}`,
        data: { ejson: JSON.stringify({ rid: notice.rid, host: this.session.baseUrl }) },
      },
      trigger: { channelId: CHANNEL },
    });
  }
}

const watchers = new Map<string, Watcher>();
let refreshing: Promise<void> = Promise.resolve();

function wanted(): string[] {
  const chosen = Background?.accounts() ?? [];
  const front = AppState.currentState === 'active' ? shownAccount() : null;
  return chosen.filter((account) => account !== front && !disabledServers().has(account));
}

function refresh(): Promise<void> {
  refreshing = refreshing.then(async () => {
    teamsRings.refresh();
    const accounts = wanted();
    for (const [account, watcher] of watchers) {
      if (accounts.includes(account)) continue;
      watcher.stop(account === shownAccount() && AppState.currentState === 'active');
      watchers.delete(account);
    }
    for (const account of accounts) {
      const running = watchers.get(account);
      if (running?.isStopped === false) continue;
      const session = await readSession(account).catch(() => null);
      // A session the server refused waits for the next sign-in.
      if (session === null || session.authToken === running?.session.authToken) continue;
      const watcher = new Watcher(session);
      watchers.set(account, watcher);
      void watcher.start().catch(() => { watcher.stop(); watchers.delete(account); });
    }
  }).catch(() => {});
  return refreshing;
}

export async function receiveInBackground(): Promise<void> {
  const service = Background;
  if (service === null) return;
  await Notifications.setNotificationChannelAsync(CHANNEL, {
    name: 'Messages', importance: Notifications.AndroidImportance.HIGH, vibrationPattern: [0, 250],
  }).catch(() => {});
  await refresh();
  await new Promise<void>((done) => {
    const subscriptions = [
      service.addListener('check', () => { void refresh(); for (const watcher of watchers.values()) watcher.check(); }),
      service.addListener('changed', () => {
        void refresh();
        if (service.accounts().length > 0) return;
        for (const subscription of subscriptions) subscription.remove();
        done();
      }),
      AppState.addEventListener('change', () => void refresh()),
      { remove: onShownAccountChange(() => void refresh()) },
    ];
  });
}
