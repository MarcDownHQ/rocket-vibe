import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { setTimeout as sleep } from 'node:timers/promises';
import { NativeChat } from '../providers/vibez/chat.ts';
import { NativeTransport } from '../providers/vibez/transport.ts';

const { discovery } = JSON.parse(readFileSync(new URL('../../../docs/protocol/v1.fixture.json', import.meta.url), 'utf8'));
const session = {
  userId: 'user', kind: 'vibez', nativeInstanceId: discovery.instance_id, nativeDataEpoch: discovery.data_epoch,
};
const empty = async () => [];
const noop = () => {};

async function measure(rtt, drops) {
  const state = { ...discovery, cursor: 'initial' };
  const store = {
    state: async () => state,
    applyBatch: async batch => { state.cursor = batch.cursor; },
    emojiCatalog: async () => null, pendingFavorites: empty, pendingReads: empty,
    pendingThreadReads: empty, pending: empty, pendingCommands: empty,
    pendingRoomOperations: empty, profileOperations: { pending: empty },
  };
  let attempts = 0;
  let aborts = 0;
  let resumed;
  let recovered;
  const wait = () => sleep(rtt);
  const transport = new NativeTransport('https://mock.invalid', async (url, { signal }) => {
    assert.equal(url, 'https://mock.invalid/.well-known/vibez');
    if (++attempts <= drops) {
      setTimeout(() => chat.suspend(), 1100);
      setTimeout(resume, 1500);
      return new Promise((_, reject) => signal.addEventListener('abort', () => {
        aborts++;
        reject(signal.reason);
      }, { once: true }));
    }
    recovered = performance.now();
    await wait();
    return Response.json(discovery);
  });
  transport.me = async () => { await wait(); return { id: session.userId }; };
  transport.changes = async cursor => {
    assert.equal(cursor, 'initial');
    await wait();
    return { protocol_version: 1, changes: [], cursor: 'caught-up', has_more: false };
  };
  transport.socketUrl = async cursor => {
    assert.equal(cursor, 'caught-up');
    await wait();
    return 'wss://mock.invalid/';
  };
  const chat = new NativeChat(session, store, noop, { transport, socket: () => {
    const socket = { close: noop };
    setTimeout(() => { socket.readyState = 1; socket.onopen(); }, rtt);
    return socket;
  } });
  function resume() {
    resumed = performance.now();
    chat.resume();
  }
  const start = performance.now();
  try {
    await new Promise((resolve, reject) => {
      chat.subscribe(() => {
        if (chat.status.online) resolve();
        if (chat.status.error) reject(new Error(chat.status.error));
      });
      resume();
    });
    const online = performance.now();
    assert.equal(attempts, drops + 1);
    assert.equal(aborts, drops);
    return {
      rtt, drops, attempts, aborts, totalMs: Math.round(online - start),
      waitForDiscoveryMs: Math.round(recovered - resumed), fromLastResumeMs: Math.round(online - resumed),
    };
  } finally {
    chat.stop();
  }
}

await measure(1, 0);
for (const [rtt, drops] of [[10, 0], [200, 0], [200, 1], [200, 3]]) {
  console.log(await measure(rtt, drops));
}
