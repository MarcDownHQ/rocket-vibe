import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { runnerImport } from "vite";
import { Model } from "../src/store.ts";
import { matchRooms } from "../src/room-match.ts";

const {
  module: { RoomList },
} = await runnerImport("./src/ui/rooms.tsx");

function snapshot(count, depth) {
  const rooms = Array.from({ length: count }, (_, i) => ({
    id: "room-" + i,
    name: "Room " + i,
    kind: "public",
  }));
  const messages = rooms.flatMap(({ id }, i) =>
    Array.from({ length: depth }, (_, p) => ({
      id: id + "-" + p,
      room_id: id,
      position: String(p + 1),
      revision: "1",
      created_at: new Date(
        1762000000000 + ((i * 2654435761) % 65537) * 1000 + p * 60000,
      ).toISOString(),
      text: "A synthetic message",
      author: { username: "Example", id: "u" },
    })),
  );
  return { protocol_version: 1, cursor: "1", rooms, messages };
}

function render(app, query) {
  if (query === undefined)
    return renderToStaticMarkup(createElement(RoomList, { app }));
  const latest = app.model.latestByRoom();
  return matchRooms(
    [...app.model.rooms.values()],
    query,
    app.roomName,
    (room) => Date.parse(latest.get(room.id)?.created_at || "") || 0,
  ).map((room) => room.id);
}

async function compare(count, depth, event, query) {
  const initial = snapshot(count, depth);
  const reference = new Model(),
    current = new Model();
  reference.latestByRoom = () => ({
    get: (id) => reference.timeline(id).at(-1),
  });
  current.timeline = () => assert.fail("full timeline during render");
  const live = {
    rooms: initial.rooms.map(({ id }) => ({ room_id: id })),
    presence: [],
  };
  const apps = [reference, current].map((model) => {
    model.replace(initial);
    return { model, live, roomName: (room) => room.name };
  });
  const times = [[], []];
  for (let i = 0; i <= 5; i++) {
    const reset = event === "reset" && snapshot(count, depth + i);
    if (event === "edit" && i) await delay(125);
    const results = apps.map((app, index) => {
      const start = performance.now();
      if (reset) app.model.replace(reset);
      if (event === "edit")
        app.model.put({
          ...initial.messages[depth - 1],
          text: "Edit " + i,
          revision: String(i + 2),
        });
      const result = render(app, query);
      if (i) times[index].push(performance.now() - start);
      return result;
    });
    assert.deepEqual(results[1], results[0]);
  }
  const [timeline, singlePass] = times.map((samples) =>
    samples.sort((a, b) => a - b)[2].toFixed(2),
  );
  console.log({ count, depth, event, query, timeline, singlePass });
}

for (const [count, depth] of [
  [25, 20],
  [500, 50],
]) {
  await compare(count, depth, "sidebar");
  await compare(count, depth, "switcher", "");
  await compare(count, depth, "switcher", "Room 2");
}
await compare(100, 50, "edit");
await compare(100, 50, "reset");
