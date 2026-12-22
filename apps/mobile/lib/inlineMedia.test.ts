import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
  attachmentKind,
  fileKindOf,
  gallery,
  galleryMembers,
  PDF_PREVIEW_MAX_BYTES,
  previewsUnasked,
  shownText,
  TEXT_EXPANDED_LINES,
  TEXT_PREVIEW_LINES,
  TEXT_PREVIEW_MAX_BYTES,
  textFolds,
  textPreview,
  VIDEO_POSTER_MAX_BYTES,
} from './inlineMedia.ts';

const bytes = (text: string | Uint8Array): Uint8Array => (typeof text === 'string' ? new TextEncoder().encode(text) : text);

test('a file without a type is known by its name', () => {
  const kinds = [
    { title: 'annexe.mp4', title_link: 'https://contoso.sharepoint.com/sites/x/annexe.mp4', type: 'file' },
    { title: 'notes.TXT', title_link: '/files/1', type: 'file' },
    { title: 'song.opus', title_link: '/files/2', type: 'file' },
    { title: 'spec.pdf', title_link: '/files/3', type: 'file', format: 'PDF' },
    { title: 'archive.zip', title_link: '/files/4', type: 'file' },
    { title: 'Makefile', title_link: '/files/build.sh', type: 'file' },
    { title: 'no-extension', title_link: '/files/5', type: 'file' },
  ].map(attachmentKind);
  assert.deepEqual(kinds, ['video', 'text', 'audio', 'pdf', 'other', 'text', 'other']);
});

test('what the provider said wins', () => {
  assert.equal(attachmentKind({ title: 'x.pdf', title_link: '/f', audio_url: '/f' }), 'audio');
  assert.equal(attachmentKind({ title: 'x.txt', title_link: '/f', video_url: '/f' }), 'video');
  assert.equal(attachmentKind(null), 'other');
});

test('a MIME that names a type wins over the extension', () => {
  assert.equal(fileKindOf('application/zip', 'clip.mp4'), 'other');
  assert.equal(fileKindOf('video/quicktime', 'clip'), 'video');
  assert.equal(fileKindOf('audio/ogg; codecs=opus', 'x'), 'audio');
  assert.equal(fileKindOf('application/pdf', 'x.bin'), 'pdf');
  assert.equal(fileKindOf('text/x-rust', 'x'), 'text');
  assert.equal(fileKindOf('application/json', 'x'), 'text');
  assert.equal(fileKindOf('application/x-shellscript', 'x'), 'text');
  assert.equal(fileKindOf('application/octet-stream', 'clip.webm'), 'video');
  assert.equal(fileKindOf('binary/octet-stream', 'a.pdf'), 'pdf');
  assert.equal(fileKindOf('PDF', 'a.pdf'), 'pdf');
  assert.equal(fileKindOf('', 'a.log'), 'text');
  assert.equal(fileKindOf(null, '/file-upload/abc/report.final.PDF?x=1'), 'pdf');
  assert.equal(attachmentKind({ title: 'clip.mp4', title_link: '/f', type: 'file', format: 'application/zip' }), 'other');
  assert.equal(attachmentKind({ title: 'notes', title_link: '/f', native_file: { media_type: 'text/plain' } }), 'text');
});

test('previews are fetched unasked only when small', () => {
  assert.ok(previewsUnasked('video', VIDEO_POSTER_MAX_BYTES));
  assert.ok(!previewsUnasked('video', VIDEO_POSTER_MAX_BYTES + 1));
  assert.ok(!previewsUnasked('video', null));
  assert.ok(!previewsUnasked('pdf', 0));
  assert.ok(previewsUnasked('pdf', PDF_PREVIEW_MAX_BYTES));
  assert.ok(!previewsUnasked('pdf', PDF_PREVIEW_MAX_BYTES + 1));
  assert.ok(previewsUnasked('text', TEXT_PREVIEW_MAX_BYTES));
  assert.ok(!previewsUnasked('text', TEXT_PREVIEW_MAX_BYTES + 1));
  assert.ok(!previewsUnasked('other', 10));
  assert.ok(!previewsUnasked('audio', 10));
});

test('a text preview reads the first lines', () => {
  const small = textPreview(bytes(new Uint8Array([0xef, 0xbb, 0xbf, ...bytes('fn main() {\r\n\tlet x = 1;\r\n}\n')])));
  assert.deepEqual(small, { lines: ['fn main() {', '    let x = 1;', '}'], more: false });
  assert.ok(small !== null && !textFolds(small));
  assert.deepEqual(shownText(small!, false), ['fn main() {', '    let x = 1;', '}']);

  const long = textPreview(bytes(Array.from({ length: 250 }, (_, n) => `line ${n + 1}`).join('\n')))!;
  assert.equal(long.lines.length, TEXT_EXPANDED_LINES);
  assert.ok(long.more && textFolds(long));
  assert.equal(shownText(long, false).length, TEXT_PREVIEW_LINES);
  assert.deepEqual(shownText(long, true).slice(-2), ['line 200', '…']);

  const exact = Array.from({ length: TEXT_EXPANDED_LINES }, (_, n) => String(n + 1)).join('\n') + '\n';
  assert.equal(textPreview(bytes(exact))!.more, false);

  assert.equal(textPreview(bytes('a\rb'))?.lines.length, 2);
  assert.equal(textPreview(new Uint8Array([0x50, 0x4b, 0x03, 0x04, 0, 0, 0x62])), null);
  assert.equal(textPreview(new Uint8Array()), null);
  assert.equal(textPreview(bytes('  \n\n')), null);
  assert.equal(Array.from(textPreview(bytes('x'.repeat(5000)))!.lines[0]!).length, 1001);
  assert.deepEqual(textPreview(new Uint8Array([0x63, 0x61, 0x66, 0xe9]))!.lines, ['caf�']);
});

test('a NUL past the first 8 KiB does not make a file binary', () => {
  const data = new Uint8Array(9000).fill(0x61);
  data[8500] = 0;
  assert.notEqual(textPreview(data), null);
  data[100] = 0;
  assert.equal(textPreview(data), null);
});

test('the gallery layout of two, three and more images', () => {
  assert.equal(gallery(1), null);
  assert.equal(gallery(0), null);

  const two = gallery(2)!;
  assert.equal(two.cell, 178);
  assert.equal(two.rowHeight, 178);
  assert.deepEqual([two.width, two.height, two.rows, two.shown, two.more], [360, 178, 1, 2, 0]);
  assert.deepEqual(two.tiles.map((t) => [t.index, t.col, t.row, t.rowSpan, t.x, t.y, t.width, t.height]), [
    [0, 0, 0, 1, 0, 0, 178, 178],
    [1, 1, 0, 1, 182, 0, 178, 178],
  ]);

  const three = gallery(3)!;
  assert.equal(three.rowHeight, 134);
  assert.equal(three.height, 272);
  assert.deepEqual(three.tiles.map((t) => [t.col, t.row, t.rowSpan, t.x, t.y, t.height]), [
    [0, 0, 2, 0, 0, 272],
    [1, 0, 1, 182, 0, 134],
    [1, 1, 1, 182, 138, 134],
  ]);

  const four = gallery(4)!;
  assert.deepEqual(four.tiles.map((t) => [t.col, t.row, t.more]), [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0]]);
  assert.equal(four.more, 0);

  const seven = gallery(7)!;
  assert.equal(seven.shown, 4);
  assert.equal(seven.more, 3);
  assert.deepEqual(seven.tiles.map((t) => t.more), [0, 0, 0, 3]);
  assert.equal(seven.tiles.length, 4);
});

test('the gallery fits a narrower screen', () => {
  const narrow = gallery(2, 301)!;
  assert.equal(narrow.cell, 148);
  assert.equal(narrow.width, 300);
  assert.equal(gallery(5, 1000)!.width, 360);
});

test('gallery members are the message own uncaptioned images', () => {
  const upload = (id: string) => ({ type: 'file', title: `${id}.png`, title_link: `/file-upload/${id}/${id}.png`, image_url: `/file-upload/thumb-${id}/${id}.png` });
  assert.deepEqual(galleryMembers([upload('a'), upload('b')]), [0, 1]);
  assert.deepEqual(galleryMembers([upload('a')]), []);
  assert.deepEqual(galleryMembers([upload('a'), { ...upload('b'), description: 'a caption' }]), []);
  assert.deepEqual(galleryMembers([{ image_url: 'https://x/1' }, { image_url: 'https://x/2' }, { title: 'doc', title_link: 'https://x/doc' }]), [0, 1]);
  assert.deepEqual(
    galleryMembers([{ image_url: 'https://x/1', title_link: 'https://x/1', title: 'GIF' }, { image_url: 'https://x/2', title_link: 'https://elsewhere/page' }, { image_url: 'https://x/3' }]),
    [0, 2],
  );
  assert.deepEqual(galleryMembers([{ image_url: 'https://x/1' }, { image_url: 'https://x/doc#thumbnail', title_link: 'https://x/doc' }]), []);
  assert.deepEqual(
    galleryMembers([{ image_url: 'https://x/1' }, { image_url: 'https://x/preview', title: 'plan.docx' }, { title: 'plan.docx', title_link: 'https://x/plan.docx', type: 'file' }]),
    [],
  );
  assert.deepEqual(galleryMembers([{ image_url: 'https://x/1' }, { message_link: 'https://x/m', image_url: 'https://x/2' }]), []);
  assert.deepEqual(galleryMembers([upload('a'), upload('b'), upload('c')], (_, i) => i !== 1), [0, 2]);
});
