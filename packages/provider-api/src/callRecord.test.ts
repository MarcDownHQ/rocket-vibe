import assert from 'node:assert/strict';
import { afterEach, beforeEach, mock, test } from 'node:test';

import { callReport, candidates, CallRecord, keepCallRecords, outcome } from './callRecord.ts';

const NAME = 'Zed Quill';
const ICE = 'hunter2'.repeat(3);
let kept: Map<string, string>;

beforeEach(() => {
  kept = new Map();
  keepCallRecords({
    names: () => [...kept.keys()],
    read: (name) => kept.get(name)!,
    append: (name, text) => { kept.set(name, (kept.get(name) ?? '') + text); },
    remove: (name) => { kept.delete(name); },
    app: '1.2.3 android',
  });
});
afterEach(() => { keepCallRecords(null); mock.timers.reset(); });

const refused = (status: number, message: string) => Object.assign(new Error(message), { status });

test('a call is told step by step and names nobody', () => {
  mock.timers.enable({ apis: ['Date'], now: 1_700_000_000_000 });
  const after = (seconds: number) => mock.timers.tick(seconds * 1000);
  const record = new CallRecord('outgoing');
  record.step('rings', '1:1');
  record.step('relays', ['obtained', 3]);
  record.step('candidates gathered', ...candidates(
    `a=ice-pwd:${ICE}\r\na=candidate:1 1 udp 21 203.0.113.9 50000 typ host\r\n`
    + 'a=candidate:2 1 tcp 20 203.0.113.9 9 typ host tcptype active\r\na=candidate:3 1 UDP 19 203.0.113.9 50002 typ relay raddr 203.0.113.9 rport 1\r\n'));
  record.step('call request', outcome());
  after(2);
  record.step('progress', 'ringing');
  after(4);
  record.step('picked up');
  record.step('acknowledgement', outcome(refused(403, '4:+15550100 Bearer secret-bearer')));
  record.step('call leg', outcome(Object.assign(refused(0, 'https://teams.example/8:orgid:00000000-0000-4000-8000-0000000000bb'), { code: 'network' })));
  after(4);
  const sample = {
    sent: 500, received: 498, lost: 2, roundTripMs: 34, microphoneSilent: false, soundSilent: true,
    path: { local: 'relay', remote: 'host', transport: 'tls' }, screenReceived: { width: 1920, height: 1080, rate: 15 },
  };
  record.media({ kind: 'sample', sample }, false);
  record.media({ kind: 'picture', own: false, width: 1920, height: 1080 }, false);
  record.held('lease', outcome());
  record.held('lease', outcome());
  record.held('lease', outcome(new Error(`${NAME} at https://teams.example`)));
  after(20);
  record.step('socket', 'lost');
  after(1);
  record.media({ kind: 'state', state: 'disconnected' }, false);
  after(3);
  record.step('address', 'changed');
  after(6);
  record.media({ kind: 'state', state: NAME }, false);
  after(55);
  record.end('by Teams', NAME, { code: 0, subCode: 5001 });
  record.end('by the user', 'left');
  record.step('socket', 'back');

  const text = [...kept.values()][0]!;
  const [header, ...steps] = text.split('\n');
  assert.match(header!, /^call [0-9a-f]{8}, outgoing, 2023-11-14 22:13:20 UTC, rocket-vibe 1\.2\.3 android$/);
  assert.deepEqual(steps, [
    '    0.000 rings: 1:1',
    '    0.000 relays: obtained=3',
    '    0.000 candidates gathered: host/udp=1, host/tcp=1, relay/udp=1',
    '    0.000 call request: ok',
    '    2.000 progress: ringing',
    '    6.000 picked up',
    '    6.000 acknowledgement: status=403',
    '    6.000 call leg: no response',
    '   10.000 media path, here to there: relay, host, tls',
    '   10.000 media: sent=500, received=498, lost=2, round_trip_ms=34, microphone heard, sound silent',
    '   10.000 their share received: 1920x1080, rate=15',
    '   10.000 their share: first picture, 1920x1080',
    '   10.000 lease: ok',
    '   10.000 lease: unlisted',
    '   30.000 socket: lost',
    '   31.000 media connection: disconnected',
    '   34.000 address: changed',
    '   40.000 media connection: unlisted',
    '   95.000 end: by Teams, unlisted, code=0, sub_code=5001',
    '',
  ]);
  for (const secret of [NAME, ICE, 'orgid', '15550100', '203.0.113.9', 'secret-bearer', 'https://']) assert.ok(!text.includes(secret), secret);
});

test('the last 50 calls are kept and reported newest first, whole', () => {
  assert.equal(callReport(), null);
  for (let call = 0; call < 53; call++) kept.set(`${String(call).padStart(13, '0')}-old.txt`, `call ${call}\n`);
  const newest = new CallRecord('incoming');
  newest.step('rings', '1:1');
  assert.equal(kept.size, 50);
  const report = callReport()!;
  assert.match(report, /^call [0-9a-f]{8}, incoming, .*\n +0\.\d{3} rings: 1:1\n\ncall 52\n/);
  assert.ok(report.endsWith('\ncall 4\n'));
  kept.set('0000000000100-long.txt', 'x'.repeat(256 * 1024));
  assert.ok(!callReport()!.includes('x'.repeat(100)));
});

test('a long call keeps its steps once its samples stop', () => {
  const record = new CallRecord('outgoing');
  const sample = { sent: 1, received: 1, lost: 0, microphoneSilent: false, soundSilent: false };
  for (let i = 0; i < 5000; i++) record.media({ kind: 'sample', sample }, true);
  let over = 0;
  record.atEnd(() => { over += 1; });
  record.end('by the user', 'left');
  record.end('by Teams', 'remote_ended');
  assert.equal(over, 1);
  const text = [...kept.values()][0]!;
  assert.ok(text.length < 201 * 1024, `${text.length}`);
  assert.ok(text.endsWith('end: by the user, left\n'));
});

test('a record that cannot be written never touches the call', () => {
  const full = () => { throw new Error('disk full'); };
  keepCallRecords({ names: full, read: full, append: full, remove: full, app: '' });
  const record = new CallRecord('outgoing');
  record.step('picked up');
  record.end('by the user', 'left');
});
