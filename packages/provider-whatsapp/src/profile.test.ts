import assert from 'node:assert/strict';
import { describe, test } from 'node:test';
import { WhatsAppAccount } from './index.ts';
import type { WhatsAppNative } from './native.ts';
import type { WhatsAppProjection } from './projection.ts';
import type { WaFrame } from './frames.ts';

const account = () => {
  const sent: Record<string, unknown>[] = [];
  const native = { handle: async (_state: string, json: string) => { sent.push(JSON.parse(json)); return true; } } as unknown as WhatsAppNative;
  const a = new WhatsAppAccount('s', native, {} as WhatsAppProjection);
  const receive = (frame: WaFrame) => (a as unknown as { receive(f: WaFrame): void }).receive(frame);
  return { a, sent, receive };
};

describe('WhatsApp profiles', () => {
  test('a profile is asked by jid and answered by its own frame', async () => {
    const { a, sent, receive } = account();
    const asked = a.profile('336@s.whatsapp.net');
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(sent[0].type, 'profile');
    assert.equal(sent[0].chat, '336@s.whatsapp.net');
    const profile = { jid: '336@s.whatsapp.net', name: 'Ada', phone: '+336', about: 'Busy', business: false };
    receive({ type: 'profile', id: 'other', profile: { ...profile, name: 'Bob' } });
    receive({ type: 'profile', id: sent[0].id as string, profile });
    assert.deepEqual(await asked, profile);
  });

  test('a refusal of the request fails it', async () => {
    const { a, sent, receive } = account();
    const asked = a.profile('g@g.us');
    await new Promise((resolve) => setImmediate(resolve));
    receive({ type: 'error', code: 'invalid_chat', id: sent[0].id as string });
    await assert.rejects(asked, { message: 'profile_failed' });
  });
});
