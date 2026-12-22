import { test } from "node:test";
import assert from "node:assert/strict";
import {
  shownText,
  textFolds,
  textPreview,
  TEXT_EXPANDED_LINES,
  TEXT_PREVIEW_LINES,
} from "../src/text-preview.ts";

const bytes = (value: string | number[]) =>
  typeof value === "string"
    ? new TextEncoder().encode(value)
    : new Uint8Array(value);

test("a text preview reads the first lines", () => {
  const preview = textPreview(
    bytes([0xef, 0xbb, 0xbf, ...bytes("fn main() {\r\n\tlet x = 1;\r\n}\n")]),
  )!;
  assert.deepEqual(preview.lines, ["fn main() {", "    let x = 1;", "}"]);
  assert.ok(!preview.more && !textFolds(preview));
  assert.equal(shownText(preview, false), "fn main() {\n    let x = 1;\n}");
});

test("a long text folds to eight lines and unfolds to two hundred", () => {
  const long = Array.from({ length: 250 }, (_, n) => "line " + (n + 1)).join(
    "\n",
  );
  const preview = textPreview(bytes(long))!;
  assert.equal(preview.lines.length, TEXT_EXPANDED_LINES);
  assert.ok(preview.more && textFolds(preview));
  assert.equal(
    shownText(preview, false).split("\n").length,
    TEXT_PREVIEW_LINES,
  );
  assert.ok(shownText(preview, true).endsWith("line 200\n…"));
  const exact =
    Array.from({ length: TEXT_EXPANDED_LINES }, (_, n) => String(n + 1)).join(
      "\n",
    ) + "\n";
  assert.ok(!textPreview(bytes(exact))!.more);
  const nine = textPreview(bytes("1\n2\n3\n4\n5\n6\n7\n8\n9"))!;
  assert.ok(textFolds(nine) && !nine.more);
  assert.equal(shownText(nine, true), "1\n2\n3\n4\n5\n6\n7\n8\n9");
});

test("a binary or empty file has no preview", () => {
  assert.equal(
    textPreview(bytes([0x50, 0x4b, 0x03, 0x04, 0, 0, 0x62])),
    undefined,
  );
  assert.equal(textPreview(bytes("")), undefined);
  assert.equal(textPreview(bytes("  \n\n")), undefined);
  const late = new Uint8Array(9000).fill(0x61);
  late[8500] = 0;
  assert.ok(textPreview(late));
});

test("lines are clipped and decoding is lossy", () => {
  assert.equal(
    Array.from(textPreview(bytes("x".repeat(5000)))!.lines[0]).length,
    1001,
  );
  assert.deepEqual(textPreview(bytes([0x63, 0x61, 0x66, 0xe9]))!.lines, [
    "caf�",
  ]);
  assert.deepEqual(textPreview(bytes("a\rb"))!.lines, ["a", "b"]);
});
