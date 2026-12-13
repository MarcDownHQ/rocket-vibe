/** Simulator-only entry point. Run against disposable, seeded servers via ios-chat-smoke.sh. */
import { registerRootComponent } from 'expo';
import { getRandomBytes } from 'expo-crypto';
import * as fs from 'expo-file-system/legacy';
import { createElement, useState } from 'react';
import { Text, View } from 'react-native';
import { openDatabase } from '../db/client.ts';
import { migrateDatabase } from '../db/migrate.ts';
import { createOutboxStore, createStore, createUploadStore } from '../db/store.ts';
import { applySession, logIn, logOut, type Session } from '../lib/auth.ts';
import { mediaHeaders } from '../lib/mediaAuth.ts';
import { clientForSession, logoutSession, resumeSession } from '../lib/sessionTransport.ts';
import { protectedFileUrl } from '../lib/upload.ts';
import { idFromBytes } from '../lib/outbox.ts';
import { RestClient, TwoFactorError } from '../lib/rest.ts';
import { clearSession, readSession, saveSession } from '../lib/sessionStore.ts';
import { SyncEngine } from '../lib/sync.ts';
import { createProvider } from '../providers/index.ts';
import { loginMattermost, probeMattermost } from '../providers/mattermost/auth.ts';
import { nativeLogin, transportFor } from '../providers/vibez/auth.ts';
import { NativeChat } from '../providers/vibez/chat.ts';
import { NativeStore } from '../providers/vibez/store.ts';
import { NativeTransport } from '../providers/vibez/transport.ts';
import { transportExpo } from '../ui/transportUpload.ts';

const dir = fs.documentDirectory!;
const fixture = dir + 'chat-fixture.json';
const report = dir + 'chat-results.json';
const sleep = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));
const checks: string[] = [];
let stage = 'fixture';
let show = (_: string) => {};
function Screen() {
  const [line, update] = useState(stage);
  show = update;
  return createElement(View, { style: { flex: 1, justifyContent: 'center', backgroundColor: '#110f21', padding: 32 } },
    createElement(Text, { style: { fontSize: 24, color: '#fcbeef' } }, 'Rocket Vibe • iOS'),
    createElement(Text, { style: { fontSize: 18, color: 'white', marginTop: 16 } }, line));
}
registerRootComponent(Screen);

function expect(value: unknown): asserts value {
  if (!value) throw new Error('assertion');
}
async function waitFor(test: () => boolean | Promise<boolean>) {
  for (let attempt = 0; attempt < 80; attempt++) {
    if (await test()) return;
    await sleep(100);
  }
  throw new Error('timeout');
}
function begin(label: string) {
  stage = label;
  show(label);
}
function pass() { checks.push(stage); }

type Fixture = { vibez?: string; mattermost?: string; rocket?: { alice: string; bob: string }; totp?: string };
const rocketUrl = 'http://127.0.0.1:13000';
const mmUrl = 'http://127.0.0.1:18065';
const keep = () => false;
const newId = () => idFromBytes(getRandomBytes(12));

async function account(session: Session) {
  const rest = clientForSession(session, () => {});
  const provider = createProvider(session, rest, newId);
  await migrateDatabase(session.baseUrl, session.userId);
  const { raw, writeQueue } = openDatabase(session.baseUrl, session.userId);
  const engine = new SyncEngine(createStore(raw, writeQueue), provider.translator);
  const ingest = async (doc: Record<string, unknown>) => { await engine.ingestMessages([doc]); };
  const outbox = provider.createOutbox(createOutboxStore(raw, writeQueue), ingest);
  const uploads = provider.createUploadQueue(createUploadStore(raw, writeQueue), transportExpo, ingest);
  const listener = provider.listener;
  const message = (rid: string, text: string) => raw.getFirstSync<{id: string; author: string; parent: string | null}>(
    'SELECT id, author_id AS author, thread_id AS parent FROM messages WHERE rid=? AND text=?', rid, text);
  const server = async (id: string) => {
    const doc = await provider.fetchMessage(id);
    return doc && provider.translator.toMessage(doc);
  };
  return { provider, listener, engine, raw, message, server, outbox, uploads, rest };
}

async function chat(url: string, password: string, bobPassword: string) {
  const mm = url === mmUrl;
  const step = (label: string) => begin((mm ? 'Mattermost' : 'Rocket.Chat') + ' • ' + label);
  const login = (user: string, password: string) => mm ? loginMattermost(url, user, password) : logIn(new RestClient(url), { user, password });
  step('login and Keychain resume');
  if (mm) expect(await probeMattermost(url) !== null);
  const first = await login(mm ? 'rvadmin' : 'alice', password);
  await saveSession(first);
  const saved = await readSession(url);
  expect(saved?.userId === first.userId);
  const session = await resumeSession(clientForSession(saved, () => {}), saved);
  const bob = await login('bob', bobPassword);
  expect(session.userId === first.userId && session.userId !== bob.userId);
  pass();
  step('room sync');
  const a = await account(session);
  const b = await account(bob);
  const { provider, listener, engine, raw } = a;
  const actions = provider.actions;
  const room = (name: string) => raw.getFirstSync<{rid: string; type: string}>('SELECT rid,type FROM rooms WHERE name=?', name);
  let streamError = false;
  const unsubscribe = listener.onEvent(event => { void engine.apply(event).catch(() => { streamError = true; }); });
  const marker = 'ios' + Date.now();
  try {
    await provider.catchUpGlobal(engine, keep);
    const channel = room(mm ? 'dev' : 'test-public');
    const priv = room(mm ? 'secret' : 'test-prive');
    expect(channel?.type === 'c' && priv?.type === 'p');
    const { rid } = channel;
    pass();
    step('public and private history');
    for (const r of [channel, priv]) {
      await provider.loadHistory(engine, r.rid, r.type);
      expect(raw.getFirstSync('SELECT id FROM messages WHERE rid=? AND text LIKE ?', r.rid, '[seed %'));
    }
    pass();
    step('direct message');
    const dm = await actions.openOrCreateDm(bob.username, bob.userId);
    await a.outbox.send(dm.rid, marker + 'direct');
    const direct = await b.provider.historyRange(dm.rid, 'd', null, null);
    expect(direct.some(doc => b.provider.translator.toMessage(doc)?.text === marker + 'direct'));
    pass();
    step('socket subscription');
    for (const [name, key] of [...provider.initialSubscriptions(), ...provider.roomSubscriptions(rid)]) listener.subscribe(name, key);
    const connect = async () => {
      await listener.connect(session.authToken);
      await listener.armedSubscriptions();
      expect(await listener.checkAlive());
    };
    await connect();
    pass();
    step('outbox and peer confirmation');
    await a.outbox.send(rid, marker);
    const posted = await b.provider.historyRange(rid, channel.type, null, null);
    const matches = posted.map(doc => b.provider.translator.toMessage(doc)).filter(m => m?.text === marker);
    expect(matches.length === 1 && matches[0]?.authorId === session.userId);
    const id = matches[0].id;
    await waitFor(() => a.message(rid, marker)?.id === id);
    pass();
    step('live incoming post');
    await b.outbox.send(rid, marker + 'live');
    await waitFor(() => a.message(rid, marker + 'live')?.author === bob.userId);
    pass();
    step('thread reply');
    await b.outbox.send(rid, marker + 'reply', id);
    await provider.loadThread(engine, id, keep);
    expect(a.message(rid, marker + 'reply')?.parent === id);
    pass();
    step('reaction add and remove');
    await actions.react(rid, id, 'heart', true);
    expect((await b.server(id))?.reactions?.includes('heart'));
    await actions.react(rid, id, 'heart', false);
    const unreacted = await b.server(id);
    expect(unreacted && !unreacted.reactions?.includes('heart'));
    pass();
    step('edit');
    await actions.edit(rid, id, marker + 'edited');
    expect((await b.server(id))?.text === marker + 'edited');
    pass();
    step('search');
    expect((await provider.searchMessages?.(rid, marker + 'edited'))?.some(m => m.id === id));
    pass();
    step('star and unstar');
    await actions.star(rid, id, true);
    expect((await actions.listStarred(rid)).some(m => m.id === id));
    await actions.star(rid, id, false);
    expect(!(await actions.listStarred(rid)).some(m => m.id === id));
    pass();
    step('multipart upload');
    const name = marker + '.txt', uri = fs.cacheDirectory! + name;
    await fs.writeAsStringAsync(uri, marker);
    try {
      await a.uploads.send(rid, { name, uri, type: 'text/plain', size: marker.length }, marker + 'file');
      const page = await b.provider.actions.roomFiles?.(rid, null);
      const uploaded = page?.files.find(f => f.name === name);
      expect(uploaded && uploaded.size === marker.length);
      pass();
      step('download as peer and compare bytes');
      const link = protectedFileUrl(b.rest, uploaded.source.path);
      expect(link.startsWith(url + '/'));
      const response = await fetch(link, { headers: mediaHeaders(link) });
      expect(response.ok && await response.text() === marker);
    } finally { await fs.deleteAsync(uri, { idempotent: true }); }
    pass();
    step('disconnected peer post and catch-up');
    listener.close();
    await b.outbox.send(rid, marker + 'missed');
    expect(!a.message(rid, marker + 'missed'));
    await connect();
    await provider.catchUpRoom(engine, rid, keep);
    await waitFor(() => a.message(rid, marker + 'missed')?.author === bob.userId);
    pass();
    step('socket after reconnect');
    await b.outbox.send(rid, marker + 'again');
    await waitFor(() => a.message(rid, marker + 'again')?.author === bob.userId);
    expect(!streamError);
    pass();
    step('mark read');
    await actions.markRead(rid);
    await provider.catchUpGlobal(engine, keep);
    expect(raw.getFirstSync<{unread: number}>('SELECT unread FROM subscriptions WHERE rid=?', rid)?.unread === 0);
    pass();
    step('delete and confirm on peer');
    const target = a.message(rid, marker + 'again')!;
    await b.provider.actions.delete(rid, target.id);
    const after = await provider.historyRange(rid, channel.type, null, null);
    expect(!after.some(doc => provider.translator.toMessage(doc)?.text === marker + 'again'));
    pass();
  } finally {
    unsubscribe();
    listener.close();
    b.listener.close();
    await clearSession(url);
    const results = await Promise.all([logoutSession(a.rest, session), logoutSession(b.rest, bob)]);
    if (results.every(Boolean) && !(await readSession(url))) checks.push((mm ? 'Mattermost' : 'Rocket.Chat') + ' • logout');
    else throw new Error('logout');
  }
}

async function vibez(password: string) {
  const url = 'http://127.0.0.1:13400';
  begin('Vibez • discovery and login');
  const discovery = await new NativeTransport(url).discover();
  const open = async (user: string) => {
    const session = await nativeLogin(url, discovery, { user, password });
    await migrateDatabase(url, session.userId);
    const { raw, writeQueue } = openDatabase(url, session.userId);
    const store = new NativeStore(raw, writeQueue, session);
    await store.prepare();
    return { session, store, chat: new NativeChat(session, store, newId), transport: transportFor(session) };
  };
  const alice = await open('alice');
  const bob = await open('bob');
  try {
    expect(alice.session.userId !== bob.session.userId);
    pass();
    begin('Vibez • direct room and live sync');
    const { id } = await alice.transport.direct({ user_id: bob.session.userId });
    await alice.chat.connect();
    await bob.chat.connect();
    const seen = async (room: string, mid: string) => (await bob.store.messages(room)).filter(row => row.id === mid).length === 1;
    const live = await alice.chat.send(id, 'Live delivery');
    await waitFor(() => seen(id, live));
    pass();
    begin('Vibez • queued send, draft and outbox recovery');
    alice.chat.suspend();
    const queued = await alice.chat.send(id, 'Sent from the offline outbox');
    expect((await alice.store.pending()).length === 1);
    await alice.store.drafts().write(id, 'Local draft');
    alice.chat.stop();
    alice.chat = new NativeChat(alice.session, alice.store, newId);
    await alice.chat.connect();
    await waitFor(() => seen(id, queued));
    expect((await alice.store.pending()).length === 0 && await alice.store.drafts().read(id) === 'Local draft');
    pass();
    begin('Vibez • missed message replay');
    bob.chat.suspend();
    const missed = await alice.chat.send(id, 'Posted while Bob was offline');
    bob.chat.stop();
    bob.chat = new NativeChat(bob.session, bob.store, newId);
    await bob.chat.connect();
    await waitFor(() => seen(id, missed));
    pass();
    begin('Vibez • private room invitation and delivery');
    const room = await alice.chat.createRoom('iOS ' + newId(), true);
    await waitFor(async () => (await alice.store.rooms()).some(r => r.rid === room));
    await alice.chat.invite(room, 'bob');
    await waitFor(async () => (await bob.store.rooms()).some(r => r.rid === room));
    const privatePost = await alice.chat.send(room, 'Private delivery');
    await waitFor(() => seen(room, privatePost));
    pass();
    begin('Vibez • offline membership removal clears local history and pending sends');
    bob.chat.suspend();
    await bob.chat.send(room, 'Discard on removal');
    expect((await bob.store.pending()).length === 1);
    await alice.chat.removeMember(room, bob.session.userId);
    bob.chat.stop();
    bob.chat = new NativeChat(bob.session, bob.store, newId);
    await bob.chat.connect();
    expect((await bob.store.messages(room)).length === 0 && (await bob.store.pending()).length === 0);
    expect(!(await bob.store.rooms()).some(r => r.rid === room));
    pass();
  } finally {
    alice.chat.stop();
    bob.chat.stop();
    await Promise.all([alice.transport.logout(), bob.transport.logout()]);
  }
}

async function run() {
  const config: Fixture = JSON.parse(await fs.readAsStringAsync(fixture));
  await fs.deleteAsync(fixture);
  if (config.totp && config.rocket) {
    begin('Rocket.Chat • two-factor challenge');
    const client = new RestClient(rocketUrl);
    const creds = { user: 'bob', password: config.rocket.bob };
    let challenged = false;
    try { await logIn(client, creds); } catch (e) { challenged = e instanceof TwoFactorError && e.method === 'totp'; }
    expect(challenged);
    pass();
    begin('Rocket.Chat • two-factor login');
    const session = await logIn(client, creds, { method: 'totp', code: config.totp });
    applySession(client, session);
    expect(session.username === 'bob' && await logOut(client));
    pass();
  } else {
    if (config.vibez) await vibez(config.vibez);
    if (config.mattermost) await chat(mmUrl, config.mattermost, config.mattermost);
    if (config.rocket) await chat(rocketUrl, config.rocket.alice, config.rocket.bob);
  }
  expect(checks.length > 0);
}

async function finish(passed: boolean, error?: unknown) {
  const result = { checks, passed, failed: passed ? undefined : stage,
    error: error instanceof Error ? error.name : undefined,
    status: (error as {status?: number} | undefined)?.status };
  show(result.passed ? checks.length + ' checks passed' : 'Failed at ' + stage);
  await fs.writeAsStringAsync(report, JSON.stringify(result));
}
void run().then(() => finish(true), error => finish(false, error));
