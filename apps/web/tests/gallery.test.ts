import { test } from "node:test";
import assert from "node:assert/strict";
import { gallery, splitGallery } from "../src/gallery.ts";

const places = (count: number) =>
  gallery(count)!.tiles.map(({ column, row, rowSpan, more }) => [
    column,
    row,
    rowSpan,
    more,
  ]);

test("a gallery lays out two, three, four and more", () => {
  assert.equal(gallery(0), undefined);
  assert.equal(gallery(1), undefined);
  assert.deepEqual(places(2), [
    [0, 0, 1, 0],
    [1, 0, 1, 0],
  ]);
  assert.deepEqual(places(3), [
    [0, 0, 2, 0],
    [1, 0, 1, 0],
    [1, 1, 1, 0],
  ]);
  assert.deepEqual(places(4), [
    [0, 0, 1, 0],
    [1, 0, 1, 0],
    [0, 1, 1, 0],
    [1, 1, 1, 0],
  ]);
  assert.deepEqual(places(7).at(-1), [1, 1, 1, 3]);
  assert.equal(gallery(7)!.tiles.length, 4);
});

test("a gallery's tiles are sized from its width", () => {
  const two = gallery(2)!;
  assert.deepEqual(
    two.tiles.map(({ x, y, width, height }) => [x, y, width, height]),
    [
      [0, 0, 178, 178],
      [182, 0, 178, 178],
    ],
  );
  assert.equal(two.height, 178);
  const three = gallery(3)!;
  assert.deepEqual(
    three.tiles.map(({ x, y, width, height }) => [x, y, width, height]),
    [
      [0, 0, 178, 272],
      [182, 0, 178, 134],
      [182, 138, 178, 134],
    ],
  );
  assert.equal(three.height, 272);
  assert.equal(gallery(5, 300)!.tiles[3].height, Math.round(148 * 0.75));
});

test("a gallery needs two members and keeps the others apart", () => {
  const joins = (name: string) => name.startsWith("img");
  assert.deepEqual(splitGallery(["img1", "doc", "img2"], joins), {
    gallery: ["img1", "img2"],
    others: ["doc"],
  });
  assert.deepEqual(splitGallery(["img1", "doc"], joins), {
    gallery: [],
    others: ["img1", "doc"],
  });
});
