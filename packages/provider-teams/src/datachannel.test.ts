import assert from 'node:assert/strict';
import { describe, test } from 'node:test';

import type { ScreenWish } from '@rocket-vibe/provider-api/calls';
import type { Label } from './calling.ts';
import { Channel, Inbox, messages, Routing, Watch, Wished, wishesOf, type Received, type Source, type VideoSlot } from './datachannel.ts';

const slot = (streamId: number, label: Label): VideoSlot => ({ streamId, stream: `teams-${streamId}`, label, mid: `m${streamId}` });
const bytes = (frame: number[], json: string) => Uint8Array.from([...frame, ...new TextEncoder().encode(json)]);

describe('Teams data channel', () => {
  test('meeting screens allow thirty full HD frames per second', () => {
    const request = new Channel(213).request(212, 425, true);
    assert.deepEqual(request.controlInfo, {
      sourceId: 425,
      streamMsid: 212,
      fmtParams: [{ 'max-fps': 3000, 'max-fs': 8160, 'max-mbps': 8160 * 30, 'profile-level-id': '64001f' }],
    });
  });
  test('a request is framed as the web client frames it', () => {
    const channel = new Channel(213);
    const syn = channel.syn();
    assert.deepEqual([...syn.subarray(0, 16)], [0x10, 0x0f, 0x92, 0, 0, 0, 0, 0, 0, 0xd5, 1, 0xff, 0xff, 0xff, 0xfc, 1]);
    assert.equal(new TextDecoder().decode(syn.subarray(16)), '[{"client_capabilities":["dsh","bwe","sr","ssbwe","leave","vdclc","heartbeat"],"type":"syn"}]');
    assert.equal(messages(syn)[0]!.type, 'syn');
    assert.equal(new TextDecoder().decode(channel.heartbeat().subarray(16)), '[{"state":0,"type":"heartbeat"}]');
    const request = channel.subscribe(202, 415, false);
    assert.deepEqual([...request.subarray(3, 6)], [0, 2, 0], 'the frames are counted');
    assert.equal(new TextDecoder().decode(request.subarray(16)),
      '[{"controlVideoStreaming":{"controlInfo":{"fmtParams":[{"max-fps":3000,"max-fs":8160,"max-mbps":244800,"profile-level-id":"64001f"}],"sourceId":415,"streamMsid":202},"sequenceNumber":1},"type":"sr"}]');
    const message = messages(request)[0]! as { type: string; controlVideoStreaming: { sequenceNumber: number; controlInfo: { sourceId: number; streamMsid: number } } };
    assert.equal(message.type, 'sr');
    assert.equal(message.controlVideoStreaming.sequenceNumber, 1);
    assert.equal(message.controlVideoStreaming.controlInfo.sourceId, 415);
    assert.equal(message.controlVideoStreaming.controlInfo.streamMsid, 202);
    const stop = messages(channel.subscribe(202, null, false))[0]! as typeof message;
    assert.equal(stop.controlVideoStreaming.controlInfo.sourceId, -1);
  });
  test("a long call's frames claim no other to follow", () => {
    const channel = new Channel(213);
    let last = new Uint8Array();
    for (let i = 0; i <= 256; i++) last = Uint8Array.from(channel.heartbeat());
    assert.deepEqual([...last.subarray(3, 6)], [1, 0, 0]);
    assert.equal(messages(last)[0]!.type, 'heartbeat');
  });
  test('a message in several frames is put together', () => {
    const part = (kind: number, number: number, more: number, json: string) => bytes([0x10, 0x0f, kind, number >> 8, number & 0xff, more, 0xff, 0xff, 0xff, 0xfc, 1, 0, 0, 0, 0xd5, 1], json);
    const [first, second, third] = ['[{"type":', '"vdclc",', '"sourceId":7}]'] as const;
    const inbox = new Inbox();
    assert.deepEqual(inbox.take(part(0x92, 0xffff, 2, first)), []);
    assert.deepEqual(inbox.take(part(0x12, 0, 1, second)), []);
    assert.deepEqual(inbox.take(part(0x12, 1, 0, third)), [{ type: 'vdclc', sourceId: 7 }]);
    inbox.take(part(0x92, 2, 2, first));
    assert.deepEqual(inbox.take(part(0x12, 4, 0, third)), [], 'one is missing');
    assert.deepEqual(inbox.take(part(0x92, 5, 0, '[{"type":"bwe"}]')), [{ type: 'bwe' }]);
  });
  test('the server\'s frames are read whatever their receivers', () => {
    const frame = bytes([0x10, 0x13, 0x92, 0, 0x56, 0, 0xff, 0xff, 0xff, 0xfc, 2, 0, 0, 0, 0xd5, 0, 0, 1, 0xaa, 1], '[{"history":[414,201],"type":"dsh"}]');
    assert.equal(messages(frame)[0]!.type, 'dsh');
    assert.deepEqual(messages(bytes([0x10, 0x0f, 0x81, 0, 0, 0, 0, 0, 0, 0xd5, 1, 0, 0, 1, 0xaa, 1], '{}')), []);
    assert.deepEqual(messages(Uint8Array.from([0x10])), []);
  });
  test('a live video takes a free section of its kind and leaves it when it stops', () => {
    const slots = [slot(202, 'camera'), slot(203, 'camera'), slot(212, 'screen')];
    const routing = new Routing();
    const camera = (id: number, live: boolean): Source => ({ id, screen: false, live });
    const screen = (id: number, live: boolean): Source => ({ id, screen: true, live });
    const sources = new Map<string, Source[]>();
    sources.set('8:a', [camera(415, false), screen(425, false)]);
    assert.deepEqual(routing.plan(slots, sources), []);
    sources.set('8:a', [camera(415, true), screen(425, true)]);
    assert.deepEqual(routing.plan(slots, sources), [[202, 415, false], [212, 425, true]]);
    assert.deepEqual(routing.plan(slots, sources), [], 'asked once');
    sources.set('8:b', [camera(515, true)]);
    assert.deepEqual(routing.plan(slots, sources), [[203, 515, false]]);
    assert.deepEqual(routing.shown(slots), [
      { stream: 'teams-202', member: '8:a', screen: false },
      { stream: 'teams-203', member: '8:b', screen: false },
      { stream: 'teams-212', member: '8:a', screen: true },
    ]);
    sources.set('8:a', [camera(415, false), screen(425, false)]);
    assert.deepEqual(routing.plan(slots, sources), [[202, null, false], [212, null, true]]);
    sources.delete('8:b');
    assert.deepEqual(routing.plan(slots, sources), [[203, null, false]]);
    assert.deepEqual(routing.shown(slots), []);
  });

  test('the newest of two shared screens is shown', () => {
    const slots = [slot(212, 'screen')];
    const routing = new Routing();
    const sources = new Map<string, Source[]>([['8:b', [{ id: 9, screen: true, live: true }]]]);
    assert.deepEqual(routing.plan(slots, sources), [[212, 9, true]]);
    sources.set('8:a', [{ id: 12, screen: true, live: true }]);
    assert.deepEqual(routing.plan(slots, sources), [[212, null, true], [212, 12, true]]);
    assert.deepEqual(routing.plan(slots, sources), [], 'and stays');
    assert.deepEqual(routing.asked(slots), [[212, 12, true]]);
    sources.delete('8:a');
    assert.deepEqual(routing.plan(slots, sources), [[212, null, true], [212, 9, true]], 'back to the first');
  });
});

describe('a shared screen asked of the media server', () => {
  const NONE: Received = { pictures: 0, packets: 0 };
  /** The seconds at which `watch` asks again, told `received` each second for 40 s. */
  const asks = (watch: Watch, received: (second: number) => [number, number]) => Array.from({ length: 40 }, (_, i) => i + 1).filter((second) => {
    const [pictures, packets] = received(second);
    watch.received({ pictures, packets }, second * 1000);
    return watch.due(second * 1000);
  });

  test('is asked for again until a picture comes', () => {
    assert.deepEqual(asks(new Watch(NONE, false, 0), () => [0, 0]), [2, 6, 14, 29]);
    assert.deepEqual(asks(new Watch(NONE, false, 0), () => [0, 7]), [2, 6, 14, 29], 'packets alone show nothing');
    assert.deepEqual(asks(new Watch(NONE, false, 0), (s) => [Math.max(0, s - 7), s]), [2, 6]);
    assert.deepEqual(asks(new Watch(NONE, false, 0), (s) => [s, s]), []);
  });

  test('is asked for again once frozen, not while still', () => {
    assert.deepEqual(asks(new Watch(NONE, false, 0), (s) => [Math.min(s, 3), Math.min(s, 3)]), [], 'nothing comes of a still screen');
    assert.deepEqual(asks(new Watch(NONE, false, 0), (s) => [Math.ceil(s / 3), s]), [], 'a picture now and then');
    assert.deepEqual(asks(new Watch(NONE, false, 0), (s) => [Math.min(s, 3), s]).slice(0, 3), [9, 11, 15], 'packets and no picture for 5 s');
  });

  test("the former sharer's last pictures do not count", () => {
    const before = { pictures: 50, packets: 900 };
    const watch = new Watch(before, true, 0);
    watch.received({ pictures: 52, packets: 930 }, 500);
    assert.notEqual(watch.at, null);
    assert.deepEqual(asks(watch, () => [52, 930]), [2, 6, 14, 29]);
    assert.deepEqual(asks(new Watch(before, false, 0), (s) => [s, s]), [], 'a new connection counts from zero');
  });
});

describe("the server's wish of this side's shared screen", () => {
  const NO_CEILING: ScreenWish = { blocks: null, rate: null, bits: null, fresh: false };
  const fresh = (wish: ScreenWish): ScreenWish => ({ ...wish, fresh: true });

  test('is read from a push and from the data channel', () => {
    const format = 'KeyFrame=1;max-fs=3600;max-fps=1500;max-mbps=54000;max-br=900;profile-level-id=42C02A';
    assert.deepEqual(wishesOf({ sequenceNumber: 7, controlInfo: [{ control: 0, sourceId: 612, fmtParams: format }, { sourceId: 602, fmtParams: 'max-fs=0' }] }),
      [[612, { blocks: 3600, rate: 15, bits: 900, fresh: true }], [602, { ...NO_CEILING, blocks: 0 }]]);
    assert.deepEqual(wishesOf({ controlInfo: { sourceId: 612, fmtParams: { 'max-fs': 3600, 'max-fps': '3000.0' } } }), [[612, { ...NO_CEILING, blocks: 3600, rate: 30 }]]);
    const layers = ['max-fs=240;max-fps=750', 'KeyFrame=1;max-fps=3000.000000;max-fs=920;max-mbps=13800;rid=1;ssrc=1234'];
    assert.deepEqual(wishesOf({ type: 'vdclc', sourceId: 602, fmtParamsList: layers }), [[602, { ...NO_CEILING, blocks: 920, rate: 15, fresh: true }]]);
    assert.deepEqual(wishesOf({ type: 'vdclc', fmtParamsList: [format] }), []);
  });

  test('is told once, complete pictures kept apart', () => {
    const small: ScreenWish = { blocks: 3600, rate: 15, bits: null, fresh: false }, large = { ...small, blocks: 8160 }, none = { ...NO_CEILING, blocks: 0 };
    const wished = new Wished();
    assert.deepEqual(wished.hear(7, fresh(small), 0), fresh(small));
    for (const at of [100, 200]) {
      assert.equal(wished.hear(7, fresh(small), at), null, 'a copy of the push');
      assert.equal(wished.hear(null, fresh(small), at), null, "the data channel's word of it");
    }
    assert.deepEqual([wished.at, wished.hear(6, NO_CEILING, 210)], [null, null], 'a late one');
    assert.equal(wished.hear(8, fresh(small), 300), null, 'someone else joins at once');
    assert.deepEqual([wished.due(400), wished.at], [null, 500]);
    assert.deepEqual([wished.due(500), wished.at], [fresh(small), null]);
    assert.equal(wished.hear(9, small, 2000), null, 'nothing new');
    assert.deepEqual(wished.hear(10, large, 2000), fresh(large), 'another size');
    assert.deepEqual(wished.hear(11, small, 2100), small, 'its complete picture waits');
    assert.deepEqual(wished.due(2500), fresh(small));
    assert.deepEqual(wished.hear(12, fresh(none), 4000), none);
    assert.deepEqual(wished.hear(13, small, 5000), fresh(small), 'wanted again');
    wished.over();
    assert.deepEqual(wished.hear(14, small, 5100), fresh(small), 'another share');
  });
});
