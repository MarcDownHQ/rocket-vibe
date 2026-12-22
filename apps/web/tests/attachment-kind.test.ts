import { test } from "node:test";
import assert from "node:assert/strict";
import {
  attachmentKind,
  previewsUnasked,
  PDF_PREVIEW_MAX_BYTES,
  TEXT_PREVIEW_MAX_BYTES,
  VIDEO_POSTER_MAX_BYTES,
} from "../src/attachment-kind.ts";

test("a file without a specific type is known by its name", () => {
  assert.equal(attachmentKind(undefined, "annexe.mp4"), "video");
  assert.equal(
    attachmentKind("application/octet-stream", "clip.webm"),
    "video",
  );
  assert.equal(attachmentKind("binary/octet-stream", "a.pdf"), "pdf");
  assert.equal(attachmentKind("", "notes.TXT"), "text");
  assert.equal(attachmentKind("", "a.log"), "text");
  assert.equal(attachmentKind(null, "song.opus"), "audio");
  assert.equal(attachmentKind(undefined, "archive.zip"), "other");
  assert.equal(attachmentKind(undefined, "no-extension"), "other");
  assert.equal(attachmentKind(undefined, "a."), "other");
});

test("a type label without a slash is not a type", () => {
  assert.equal(attachmentKind("PDF", "a.pdf"), "pdf");
  assert.equal(attachmentKind("MP4", "clip.mp4"), "video");
  assert.equal(attachmentKind("PDF", "readme.md"), "text");
});

test("a named type wins over the extension", () => {
  assert.equal(attachmentKind("application/zip", "clip.mp4"), "other");
  assert.equal(attachmentKind("video/quicktime", "clip"), "video");
  assert.equal(attachmentKind("audio/ogg; codecs=opus", "x"), "audio");
  assert.equal(attachmentKind("application/pdf", "x.bin"), "pdf");
  assert.equal(attachmentKind("text/x-rust", "x"), "text");
  assert.equal(attachmentKind("Application/JSON", "x"), "text");
  assert.equal(attachmentKind("application/x-ndjson", "x.mp4"), "text");
  assert.equal(attachmentKind("image/png", "x.txt"), "other");
});

test("a name without an extension falls back to the link's last segment", () => {
  assert.equal(
    attachmentKind(undefined, "Makefile", "/files/build.sh"),
    "text",
  );
  assert.equal(
    attachmentKind(undefined, "", "/file-upload/abc/report.final.PDF?x=1"),
    "pdf",
  );
  assert.equal(
    attachmentKind(undefined, "movie.mov", "/files/notes.txt"),
    "video",
  );
});

test("previews are fetched unasked only when small", () => {
  assert.ok(previewsUnasked("video", VIDEO_POSTER_MAX_BYTES));
  assert.ok(!previewsUnasked("video", VIDEO_POSTER_MAX_BYTES + 1));
  assert.ok(!previewsUnasked("video", "2147483648"));
  assert.ok(!previewsUnasked("video", undefined));
  assert.ok(!previewsUnasked("pdf", "0"));
  assert.ok(previewsUnasked("pdf", String(PDF_PREVIEW_MAX_BYTES)));
  assert.ok(!previewsUnasked("pdf", PDF_PREVIEW_MAX_BYTES + 1));
  assert.ok(previewsUnasked("text", TEXT_PREVIEW_MAX_BYTES));
  assert.equal(TEXT_PREVIEW_MAX_BYTES, 262144);
  assert.ok(!previewsUnasked("text", TEXT_PREVIEW_MAX_BYTES + 1));
  assert.ok(!previewsUnasked("other", 10));
  assert.ok(!previewsUnasked("audio", 10));
});
