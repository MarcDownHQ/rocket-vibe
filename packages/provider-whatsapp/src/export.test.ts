import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import type { ExportProgress } from '@rocket-vibe/provider-api/provider';
import { WhatsAppAccount } from './index.ts';
import type { WhatsAppNative } from './native.ts';
import type { WhatsAppProjection } from './projection.ts';
import { parseFrame, type WaFrame } from './frames.ts';

const account = (running = true) => {
  const sent: Record<string, unknown>[] = [];
  const native = { handle: async (_state: string, json: string) => { sent.push(JSON.parse(json)); return running; } } as unknown as WhatsAppNative;
  const a = new WhatsAppAccount('s', native, {} as WhatsAppProjection);
  const receive = (frame: WaFrame) => (a as unknown as { receive(f: WaFrame): void }).receive(frame);
  return { a, sent, receive };
};
const settle = () => new Promise((resolve) => setImmediate(resolve));

describe('WhatsApp chat export', () => {
  test('sends the engine its export command and follows its own frames only', async () => {
    const { a, sent, receive } = account();
    const seen: ExportProgress[] = [];
    const run = a.export('336@s.whatsapp.net', '/cache/exports', true, (p) => seen.push(p));
    await settle();
    assert.deepEqual({ ...sent[0], id: undefined }, { type: 'export', id: undefined, chat: '336@s.whatsapp.net', path: '/cache/exports', media: true });
    const id = sent[0].id as string;
    receive(parseFrame(JSON.stringify({ type: 'export_progress', id: 'other', messages: 9, oldest_ts: 1 }))!);
    receive(parseFrame(JSON.stringify({ type: 'export_progress', id, messages: 120, oldest_ts: 1700000000000 }))!);
    receive(parseFrame(JSON.stringify({ type: 'export_done', id, path: '/cache/exports/WhatsApp Chat with Ada.zip', messages: 130, complete: true, missing_media: 2 }))!);
    assert.deepEqual(seen, [{ messages: 120, oldestTs: 1700000000000 }]);
    assert.deepEqual(await run.done, { path: '/cache/exports/WhatsApp Chat with Ada.zip', messages: 130, complete: true, reason: null, missingMedia: 2 });
  });

  test('an incomplete export carries its reason', async () => {
    const { a, sent, receive } = account();
    const run = a.export('g@g.us', '/x', false, () => {});
    await settle();
    receive({ type: 'export_done', id: sent[0].id as string, path: '/x/a.txt', messages: 50, complete: false, reason: 'history_unavailable' });
    const result = await run.done;
    assert.equal(result.complete, false);
    assert.equal(result.reason, 'history_unavailable');
  });

  test('cancelling sends export_cancel for the same id', async () => {
    const { a, sent } = account();
    const run = a.export('g@g.us', '/x', false, () => {});
    await settle();
    run.cancel();
    await settle();
    assert.deepEqual(sent[1], { type: 'export_cancel', id: sent[0].id });
  });

  test('an engine that is not running ends the export at once', async () => {
    const { a } = account(false);
    const result = await a.export('g@g.us', '/x', false, () => {}).done;
    assert.deepEqual(result, { path: '', messages: 0, complete: false, reason: 'not_connected', missingMedia: 0 });
  });

  test('releasing the engine ends an export still waiting', async () => {
    const { a } = account();
    const run = a.export('g@g.us', '/x', false, () => {});
    await settle();
    a.release();
    assert.equal((await run.done).reason, 'not_connected');
  });
});
