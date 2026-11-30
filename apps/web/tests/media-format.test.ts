import { test } from "node:test";
import assert from "node:assert/strict";
import { servableType } from "../src/media-format.ts";

test("a declared type off the server's allowlist becomes octet-stream", () => {
  assert.equal(servableType("text/html"), "application/octet-stream");
  assert.equal(servableType("image/svg+xml"), "application/octet-stream");
  assert.equal(servableType("TEXT/PLAIN"), "application/octet-stream");
  assert.equal(servableType(""), "application/octet-stream");
});

test("an allowed type is kept", () => {
  for (const mime of [
    "image/png",
    "video/mp4",
    "application/pdf",
    "text/plain",
  ]) {
    assert.equal(servableType(mime), mime);
  }
});
