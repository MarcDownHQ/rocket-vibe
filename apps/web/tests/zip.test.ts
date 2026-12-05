import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Zip, crc32, dosTime } from "../src/zip.ts";

test("crc32 is the zip checksum, chainable", () => {
  const bytes = new TextEncoder().encode("123456789");
  assert.equal(crc32(bytes), 0xcbf43926);
  assert.equal(
    crc32(bytes.subarray(4), crc32(bytes.subarray(0, 4))),
    0xcbf43926,
  );
  assert.equal(crc32(new Uint8Array()), 0);
});

test("a stored zip holds every file at its offset with its checksum", async () => {
  const when = new Date(2026, 11, 5, 14, 3, 30);
  const photo = new Uint8Array(5000).map((_, i) => (i * 7) & 0xff);
  const text = "05/12/2026, 14:03 - Alice: Hello\n".repeat(200);
  const zip = new Zip();
  await zip.add("IMG-20261205-WA0001.jpg", new Blob([photo]), when);
  await zip.add("WhatsApp Chat with Équipe.txt", new Blob([text]), when);
  await assert.rejects(zip.add("IMG-20261205-WA0001.jpg", new Blob([]), when));
  const blob = zip.finish();
  assert.equal(blob.type, "application/zip");
  const bytes = new Uint8Array(await blob.arrayBuffer());
  const view = new DataView(bytes.buffer);
  const end = bytes.length - 22;
  assert.equal(view.getUint32(end, true), 0x06054b50);
  assert.equal(view.getUint16(end + 10, true), 2);
  let at = view.getUint32(end + 16, true);
  assert.equal(view.getUint32(end + 12, true), end - at);
  const stamp = dosTime(when);
  const found: [string, Uint8Array][] = [];
  for (let n = 0; n < 2; n++) {
    assert.equal(view.getUint32(at, true), 0x02014b50);
    assert.equal(view.getUint16(at + 8, true) & 0x0800, 0x0800);
    assert.equal(view.getUint16(at + 10, true), 0);
    assert.equal(view.getUint16(at + 12, true), stamp.time);
    assert.equal(view.getUint16(at + 14, true), stamp.date);
    const crc = view.getUint32(at + 16, true),
      size = view.getUint32(at + 20, true);
    assert.equal(view.getUint32(at + 24, true), size);
    const nameLength = view.getUint16(at + 28, true),
      extra = view.getUint16(at + 30, true),
      comment = view.getUint16(at + 32, true),
      local = view.getUint32(at + 42, true);
    const name = new TextDecoder().decode(
      bytes.subarray(at + 46, at + 46 + nameLength),
    );
    assert.equal(view.getUint32(local, true), 0x04034b50);
    assert.equal(view.getUint32(local + 14, true), crc);
    const start =
      local +
      30 +
      view.getUint16(local + 26, true) +
      view.getUint16(local + 28, true);
    const data = bytes.subarray(start, start + size);
    assert.equal(crc32(data), crc);
    found.push([name, data]);
    at += 46 + nameLength + extra + comment;
  }
  assert.equal(found[0][0], "IMG-20261205-WA0001.jpg");
  assert.deepEqual(found[0][1], photo);
  assert.equal(found[1][0], "WhatsApp Chat with Équipe.txt");
  assert.equal(new TextDecoder().decode(found[1][1]), text);
  assert.equal(dosTime(when).time, (14 << 11) | (3 << 5) | 15);
  assert.equal(dosTime(when).date, (46 << 9) | (12 << 5) | 5);
});

test("an archive tool reads it back", async (t) => {
  let tool = "";
  for (const candidate of ["unzip", "bsdtar"])
    try {
      execFileSync(candidate, [candidate === "unzip" ? "-v" : "--version"], {
        stdio: "ignore",
      });
      tool = candidate;
      break;
    } catch {}
  if (!tool) return t.skip("no unzip or bsdtar");
  const zip = new Zip();
  await zip.add("a.txt", new Blob(["alpha\n"]));
  await zip.add("Équipe b.bin", new Blob([new Uint8Array([0, 1, 2, 255])]));
  const dir = mkdtempSync(join(tmpdir(), "rv-zip-"));
  try {
    const path = join(dir, "out.zip");
    writeFileSync(path, new Uint8Array(await zip.finish().arrayBuffer()));
    const listing = execFileSync(
      tool,
      tool === "unzip" ? ["-l", path] : ["-tf", path],
    ).toString();
    assert.match(listing, /a\.txt/);
    assert.match(listing, /Équipe b\.bin/);
    if (tool === "unzip") execFileSync("unzip", ["-tq", path]);
    else execFileSync("bsdtar", ["-xOf", path, "a.txt"]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
