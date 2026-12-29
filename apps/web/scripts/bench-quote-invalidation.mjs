import assert from "node:assert/strict";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { getHeapStatistics } from "node:v8";
import { Model } from "../src/store.ts";

assert.ok(
  global.gc && process.argv[2],
  "Run with --expose-gc and a baseline store.ts path",
);
const { Model: Baseline } = await import(
  pathToFileURL(resolve(process.argv[2]))
);
const median = (values) =>
  values.toSorted((a, b) => a - b)[Math.floor(values.length / 2)];
const allocated = () => getHeapStatistics().total_allocated_bytes;

function fixture(count, depth, quotes) {
  const author = { id: "u", username: "alice", display_name: "Alice" };
  const created_at = "2026-10-08T10:00:00Z";
  const rooms = Array.from({ length: count }, (_, i) => ({
    id: "room" + i,
    name: "room" + i,
    kind: "public",
    revision: "1",
  }));
  const messages = Array.from({ length: count * depth }, (_, i) => {
    const room_id = rooms[Math.floor(i / depth)].id;
    const message = {
      id: "m" + i,
      room_id,
      position: String(i + 1),
      revision: "1",
      author: { ...author },
      text: "message " + i,
      created_at,
    };
    if (quotes && i % 20 === 1)
      message.quotes = [
        {
          reference: { room_id, message_id: "m" + (i - 1), revision: "1" },
          view_position: "1",
          excerpt: {
            author: { ...author },
            text: "quoted " + (i - 1),
            created_at,
            revision: "1",
            membership_version: "one",
          },
        },
      ];
    return message;
  });
  return { protocol_version: 1, cursor: "start", rooms, messages };
}

function compare(
  name,
  count,
  depth,
  edits,
  size = 50,
  pages = 1,
  quotes = true,
) {
  const snapshot = fixture(count, depth, quotes);
  const batches = Array.from({ length: pages }, (_, page) => ({
    protocol_version: 1,
    cursor: String(page),
    has_more: page + 1 < pages,
    changes: Array.from({ length: size }, (_, i) => ({
      type: "message_upsert",
      data:
        i < edits
          ? {
              ...snapshot.messages[i === 41 ? 50 : i],
              revision: String(page + 2),
              text: "edited " + i,
            }
          : {
              ...snapshot.messages[0],
              id: "new" + i,
              position: String(snapshot.messages.length + i + 1),
            },
    })),
  }));
  const pair = [new Baseline(), new Model()].map((model) => ({
    model,
    times: [],
    bytes: [],
  }));
  for (let trial = -3; trial < 9; trial++) {
    for (const sample of trial % 2 ? pair : pair.toReversed()) {
      sample.model.replace(snapshot);
      global.gc();
      const before = allocated(),
        start = performance.now();
      for (const batch of batches) sample.model.batch(batch);
      const time = performance.now() - start,
        bytes = allocated() - before;
      if (trial >= 0) {
        sample.times.push(time);
        sample.bytes.push(bytes);
      }
    }
  }
  assert.deepEqual(pair[1].model.snapshot(), pair[0].model.snapshot());
  if (quotes && edits === 50) {
    assert.ok(pair[1].model.messages.get("m1").quotes[0].excerpt);
    assert.equal(pair[1].model.messages.get("m41").quotes[0].excerpt, null);
  }
  const [before, after] = pair.map(({ times, bytes }) => ({
    ms: +median(times).toFixed(4),
    allocatedBytes: Number.isFinite(bytes[0]) ? median(bytes) : null,
  }));
  console.log(JSON.stringify({ name, before, after }));
}

console.log(process.version, process.versions.v8);
compare("250 messages", 5, 50, 50);
compare("25k messages", 500, 50, 50);
compare("25k without quotes", 500, 50, 50, 50, 1, false);
compare("50 inserts", 500, 50, 0);
compare("one edit", 500, 50, 1, 1);
compare("one edit and 49 inserts", 500, 50, 1);
compare("100 one-edit frames", 500, 50, 1, 1, 100);
compare("10 catch-up pages", 500, 50, 50, 50, 10);
compare("250k messages", 500, 500, 50);
