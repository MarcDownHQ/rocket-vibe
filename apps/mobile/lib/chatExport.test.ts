import assert from 'node:assert/strict';
import { describe, test } from 'node:test';

import { type TranslateFn, translate } from '../ui/messages.ts';
import {
  collectHistory,
  ENCRYPTED_TEXT,
  type ExportEntry,
  exportEntry,
  exportFileName,
  exportText,
  localDay,
  MediaNames,
  partialPath,
  render,
  safeName,
  stamp,
} from './chatExport.ts';
import type { HistoryMessage, HistoryPage } from './provider.ts';

const t: TranslateFn = (key, params) => translate('en', key, params);
const plusOne = () => 60;
const at = (h: number, m: number) => Date.UTC(2026, 11, 5, h - 1, m);

function entry(id: string, ts: number, author: string, text: string, extra: Partial<ExportEntry> = {}): ExportEntry {
  return { id, ts, author, text, attachments: [], deleted: false, system: null, standalone: false, ...extra };
}

function message(id: string, ts: number, extra: Partial<HistoryMessage> = {}): HistoryMessage {
  return {
    id, rid: 'r', text: null, ts, authorId: 'u1', authorName: 'bob', systemType: null, threadId: null, threadCount: 0,
    threadLast: null, threadShown: false, editedAt: null, md: null, attachments: null, reactions: null, urls: null,
    callId: null, encryptedRaw: null, pinned: false, starred: null, updatedAt: ts, ...extra,
  };
}

describe('the WhatsApp export format', () => {
  test('matches the engine golden vector byte for byte', () => {
    const files = new MediaNames();
    const photo = entry('3', at(14, 5), 'Alice Martin', '', {
      attachments: [{ kind: 'image', mime: 'image/jpeg', fileName: '', caption: 'caption of the picture', file: null }],
    });
    const photoName = files.next('image', 'image/jpeg', '', localDay(photo.ts, plusOne));
    const video = entry('4', at(14, 6), 'Bob', '', {
      attachments: [{ kind: 'video', mime: 'video/mp4', fileName: '', caption: '', file: null }],
    });
    const rows: [ExportEntry, (string | null)[]][] = [
      [entry('1', at(14, 3), 'Alice Martin', 'Hello'), []],
      [entry('2', at(14, 4), 'Bob', 'first line\r\nsecond line of the same message'), []],
      [photo, [photoName]],
      [video, [null]],
      [entry('5', at(14, 7), 'Alice Martin', '', { deleted: true }), []],
      [entry('6', at(14, 8), 'Bob', '', { system: 'created the group "Team"' }), []],
      [entry('7', at(14, 9), 'Bob', '', { system: 'added Alice Martin' }), []],
      [entry('8', at(14, 10), 'Bob', ''), []],
      [entry('9', at(14, 11), 'Me Myself', 'mine'), []],
    ];
    const text = rows.map(([e, f]) => render(e, stamp(e.ts, plusOne), f) ?? '').join('');
    assert.equal(
      text,
      '05/12/2026, 14:03 - Alice Martin: Hello\n' +
        '05/12/2026, 14:04 - Bob: first line\n' +
        'second line of the same message\n' +
        '05/12/2026, 14:05 - Alice Martin: IMG-20261205-WA0001.jpg (file attached)\n' +
        'caption of the picture\n' +
        '05/12/2026, 14:06 - Bob: <Media omitted>\n' +
        '05/12/2026, 14:07 - Alice Martin: This message was deleted\n' +
        '05/12/2026, 14:08 - Bob created the group "Team"\n' +
        '05/12/2026, 14:09 - Bob added Alice Martin\n' +
        '05/12/2026, 14:11 - Me Myself: mine\n',
    );
  });

  test('a call line names nobody, and a message with several files writes one line each', () => {
    assert.equal(render(entry('c', at(9, 0), 'Bob', '', { system: 'Missed voice call', standalone: true }), 'W'), 'W - Missed voice call\n');
    const two = entry('m', at(9, 0), 'Bob', 'look', {
      attachments: [
        { kind: 'image', mime: 'image/png', fileName: '', caption: 'first', file: null },
        { kind: 'document', mime: 'application/pdf', fileName: 'a.pdf', caption: '', file: null },
      ],
    });
    assert.equal(render(two, 'W', ['IMG-1.png', null]), 'W - Bob: IMG-1.png (file attached)\nlook\nfirst\nW - Bob: <Media omitted>\n');
  });

  test('the text is oldest first, whatever order the pages came in', () => {
    const text = exportText([entry('b', at(10, 1), 'A', 'second'), entry('a', at(10, 0), 'A', 'first')], plusOne);
    assert.equal(text, '05/12/2026, 10:00 - A: first\n05/12/2026, 10:01 - A: second\n');
  });

  test('stamps and days are local', () => {
    assert.equal(stamp(Date.UTC(2026, 0, 1, 23, 30), plusOne), '02/01/2026, 00:30');
    assert.equal(localDay(Date.UTC(2026, 0, 1, 23, 30), plusOne), '20260102');
  });
});

describe('media names', () => {
  test('count in order and never repeat, like the engine', () => {
    const files = new MediaNames();
    assert.equal(files.next('image', 'image/jpeg', '', '20261205'), 'IMG-20261205-WA0001.jpg');
    assert.equal(files.next('voice', 'audio/ogg; codecs=opus', '', '20261205'), 'PTT-20261205-WA0002.ogg');
    assert.equal(files.next('document', 'application/pdf', 'report.pdf', '20261205'), 'report.pdf');
    assert.equal(files.next('document', 'application/pdf', 'report.pdf', '20261206'), 'report (2).pdf');
    assert.equal(files.next('document', 'application/pdf', '', '20261206'), 'DOC-20261206-WA0003.pdf');
    assert.equal(files.next('gif', 'video/mp4', '', '20261206'), 'VID-20261206-WA0004.mp4');
    assert.equal(files.next('sticker', 'image/webp', '', '20261206'), 'STK-20261206-WA0005.webp');
    assert.equal(files.next('audio', 'audio/mpeg', '', '20261206'), 'AUD-20261206-WA0006.mp3');
    assert.equal(files.next('document', '', 'a/b:c.txt', '20261206'), 'a_b_c.txt');
    const gone = files.next('image', 'image/jpeg', '', '20261207');
    files.undo(gone);
    assert.equal(files.next('image', 'image/jpeg', '', '20261207'), 'IMG-20261207-WA0007.jpg');
  });

  test('an image keeps the extension its own name gives', () => {
    assert.equal(new MediaNames().next('image', 'image/jpeg', 'shot.png', '20261205'), 'IMG-20261205-WA0001.png');
  });
});

describe('file names', () => {
  test('safe on every file system, like the engine', () => {
    assert.equal(safeName('Team: "A/B"?'), 'Team_ _A_B__');
    assert.equal(safeName(' ..hidden. '), 'hidden');
    assert.equal(safeName('...'), 'chat');
    assert.equal(Array.from(safeName('é'.repeat(300))).length, 120);
  });

  test('a partial export says so in its name', () => {
    assert.equal(exportFileName('Team', false), 'WhatsApp Chat with Team.txt');
    assert.equal(partialPath(`/cache/exports/${exportFileName('Team', true)}`), '/cache/exports/WhatsApp Chat with Team (partial).zip');
    assert.equal(partialPath('/cache/exports/WhatsApp Chat with A.B.txt'), '/cache/exports/WhatsApp Chat with A.B (partial).txt');
    assert.equal(partialPath('/x.y/noext'), '/x.y/noext (partial)');
  });
});

describe('history messages as export entries', () => {
  const ctx = { t, author: (m: HistoryMessage) => (m.authorName === 'bob' ? 'Bob' : '?') };

  test('a system message is its sentence after the actor, a call stands alone', () => {
    assert.deepEqual(exportEntry(message('1', 1, { systemType: 'au', text: 'alice' }), ctx).system, 'added alice to the channel');
    const call = exportEntry(message('2', 1, { systemType: 'rv-call-missed' }), ctx);
    assert.equal(call.standalone, true);
    assert.equal(render(call, 'W'), 'W - 📞 Missed call\n');
  });

  test('a deleted or removed message keeps its place', () => {
    assert.equal(exportEntry(message('1', 1, { deleted: true, text: 'x' }), ctx).deleted, true);
    assert.equal(exportEntry(message('2', 1, { systemType: 'rm' }), ctx).deleted, true);
  });

  test('an encrypted message is its plaintext when readable, a marker otherwise', () => {
    const locked = message('1', 1, { systemType: 'e2e', encryptedRaw: '{}' });
    assert.equal(exportEntry(locked, ctx).text, ENCRYPTED_TEXT);
    const read = exportEntry(locked, { ...ctx, decrypt: () => ({ text: 'secret', attachments: null }) });
    assert.equal(read.text, 'secret');
    assert.equal(read.system, null);
  });

  test('files become attachments with their caption; quotes and previews do not', () => {
    const e = exportEntry(message('1', 1, {
      text: '',
      attachments: JSON.stringify([
        { title: 'report.pdf', title_link: '/file-upload/f1/report.pdf', type: 'file', mime_type: 'application/pdf', description: 'Q3' },
        { image_url: '/file-upload/f2/p.jpg', image_type: 'image/jpeg', title: 'p.jpg' },
        { message_link: 'https://x/msg', text: 'quoted' },
      ]),
    }), ctx);
    assert.deepEqual(e.attachments.map((a) => [a.kind, a.fileName, a.caption]), [['document', 'report.pdf', 'Q3'], ['image', 'p.jpg', '']]);
  });
});

describe('reading the whole history', () => {
  const page = (ids: string[], next: string | null): HistoryPage => ({ messages: ids.map((id, i) => message(id, 1000 - i)), next });
  const run = (source: (cursor: string | null) => Promise<HistoryPage>, cancelAfter = Infinity) => {
    const got: string[] = [];
    const waits: number[] = [];
    let calls = 0;
    const done = collectHistory(async (cursor) => { calls++; return source(cursor); }, {
      onPage: (ms) => got.push(...ms.map((m) => m.id)),
      onProgress: () => {},
      cancelled: () => calls > cancelAfter,
      sleep: async (ms) => { waits.push(ms); },
    });
    return { done, got, waits };
  };

  test('pages until the first message, each message once', async () => {
    const pages: Record<string, HistoryPage> = { start: page(['c', 'b'], 'p2'), p2: page(['b', 'a'], null) };
    const { done, got } = run(async (cursor) => pages[cursor ?? 'start']!);
    assert.deepEqual(await done, { complete: true });
    assert.deepEqual(got, ['c', 'b', 'a']);
  });

  test('a rate limit is waited out, never a reason to stop', async () => {
    let refusals = 5;
    const { done, got, waits } = run(async () => {
      if (refusals-- > 0) throw Object.assign(new Error('Too many requests'), { status: 429 });
      return page(['a'], null);
    });
    assert.deepEqual(await done, { complete: true });
    assert.deepEqual(got, ['a']);
    assert.ok(waits.reduce((a, b) => a + b, 0) >= 5 * 15_000);
  });

  test('a refusal ends the read short, with what came before it', async () => {
    const { done, got } = run(async (cursor) => {
      if (cursor === null) return page(['b'], 'older');
      throw Object.assign(new Error('forbidden'), { status: 403 });
    });
    assert.deepEqual(await done, { complete: false, reason: 'refused' });
    assert.deepEqual(got, ['b']);
  });

  test('a server that stays unreachable ends the read after a few tries', async () => {
    const { done, waits } = run(async () => { throw new TypeError('Network request failed'); });
    assert.deepEqual(await done, { complete: false, reason: 'unreachable' });
    assert.equal(waits.length > 0, true);
  });

  test('a cursor met twice is not followed again', async () => {
    const { done } = run(async () => page(['a'], 'same'));
    assert.deepEqual(await done, { complete: false, reason: 'history_unavailable' });
  });

  test('cancelling stops between pages', async () => {
    const { done } = run(async () => page(['a'], String(Math.random())), 2);
    assert.deepEqual(await done, { complete: false, reason: 'cancelled' });
  });
});
