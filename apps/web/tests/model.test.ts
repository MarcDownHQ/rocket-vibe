import { test } from "node:test";
import assert from "node:assert/strict";
import { Model, newer } from "../src/store.ts";
import type { Message, Room, MessageQuote } from "../src/protocol.ts";
const user = { id: "u", username: "alice", display_name: "Alice" };
const room = (id: string, member = "one"): Room => ({
  id,
  name: id,
  kind: "public",
  revision: "1",
  read_state: {
    room_id: id,
    membership_version: member,
    favorite_revision: "1",
    revision: "1",
    root_position: "0",
    reply_position: "0",
    unread_roots: "0",
    unread_replies: "0",
    mentions: "0",
    group_mentions: "0",
    favorite: false,
  },
});
const message = (
  id: string,
  position: string,
  room_id = "room",
  revision = "1",
): Message => ({
  id,
  position,
  room_id,
  revision,
  author: user,
  text: id,
  created_at: "2026-10-08T10:00:00Z",
});
test("orders durable positions beyond JavaScript safe integers without collision", () => {
  const model = new Model();
  model.rooms.set("room", room("room"));
  model.put(message("b", "9007199254740993"));
  model.put(message("a", "9007199254740992"));
  assert.deepEqual(
    model.timeline("room").map((item) => item.id),
    ["a", "b"],
  );
  assert.ok(newer("9007199254740994", "9007199254740993"));
});
test("an old history page never resurrects a deleted message", () => {
  const model = new Model();
  model.put({ ...message("a", "1", "room", "9"), deleted: true });
  model.put(message("a", "1", "room", "2"));
  assert.equal(model.messages.get("a")?.deleted, true);
  assert.deepEqual(model.timeline("room"), []);
});
test("stale history preserves the independently versioned private star", () => {
  const model = new Model();
  model.put({
    ...message("a", "1"),
    personal_star: { present: true, revision: "9" },
  });
  model.put({
    ...message("a", "1"),
    personal_star: { present: false, revision: "0" },
  });
  assert.deepEqual(model.messages.get("a")?.personal_star, {
    present: true,
    revision: "9",
  });
});
test("a newer public edit keeps the latest private star when not personalized", () => {
  const model = new Model();
  model.put({
    ...message("a", "1"),
    personal_star: { present: true, revision: "9" },
  });
  model.put({ ...message("a", "1", "room", "2"), text: "edited" });
  assert.equal(model.messages.get("a")?.text, "edited");
  assert.deepEqual(model.messages.get("a")?.personal_star, {
    present: true,
    revision: "9",
  });
});
test("a newer private star applies without rolling back a newer public edit", () => {
  const model = new Model();
  model.put({
    ...message("a", "1", "room", "4"),
    text: "edited",
    personal_star: { present: true, revision: "9" },
  });
  model.put({
    ...message("a", "1"),
    personal_star: { present: false, revision: "10" },
  });
  assert.equal(model.messages.get("a")?.text, "edited");
  assert.equal(model.messages.get("a")?.revision, "4");
  assert.deepEqual(model.messages.get("a")?.personal_star, {
    present: false,
    revision: "10",
  });
});
test("a private follow keeps its own revision, like the star", () => {
  const model = new Model();
  model.put({
    ...message("a", "1"),
    personal_follow: { present: true, revision: "9" },
  });
  // A public refresh of the root (a new reply) carries no personal state.
  model.put({ ...message("a", "1", "room", "5") });
  assert.deepEqual(model.messages.get("a")?.personal_follow, {
    present: true,
    revision: "9",
  });
  // An older personalized read never rolls it back; a newer one applies.
  model.put({
    ...message("a", "1", "room", "5"),
    personal_follow: { present: false, revision: "0" },
  });
  assert.equal(model.messages.get("a")?.personal_follow?.present, true);
  model.put({
    ...message("a", "1", "room", "5"),
    personal_follow: { present: false, revision: "12" },
  });
  assert.equal(model.messages.get("a")?.personal_follow?.present, false);
});
test("a reply also sent to the room shows among the roots of the loaded window", () => {
  const model = new Model();
  model.put(message("root", "10"));
  model.put({ ...message("hidden", "11"), reply_to: "root" });
  model.put({
    ...message("shown", "12"),
    reply_to: "root",
    also_in_room: true,
  });
  // Older than every loaded root: paging would skip what lies between.
  model.put({ ...message("old", "2"), reply_to: "x", also_in_room: true });
  assert.deepEqual(
    model.timeline("room").map((item) => item.id),
    ["root", "shown"],
  );
  assert.deepEqual(
    model.timeline("room", "root").map((item) => item.id),
    ["hidden", "shown"],
  );
});
test("room previews match the last visible timeline item across rooms", () => {
  const model = new Model();
  const rooms = ["room", "broadcast", "hidden", "empty", "tie", "position"];
  for (const id of rooms) model.rooms.set(id, room(id));
  const broadcast = (id: string, position: string, roomId: string) => ({
    ...message(id, position, roomId),
    reply_to: "thread",
    also_in_room: true,
  });
  model.put(broadcast("z", "11", "room"));
  model.put(message("a", "11"));
  model.put({ ...message("deleted", "15"), deleted: true });
  model.put({ ...message("hidden", "12"), reply_to: "a" });
  model.put(broadcast("outside", "2", "room"));
  model.put(broadcast("only", "3", "broadcast"));
  model.put({ ...message("private", "12", "hidden"), reply_to: "thread" });
  model.put(broadcast("é", "5", "tie"));
  model.put(message("e\u0301", "5", "tie"));
  model.put(message("first", "9007199254740993", "position"));
  model.put({
    ...message("second", "9007199254740992", "position"),
    created_at: "2026-10-09T10:00:00Z",
  });
  const latest = model.latestByRoom();
  for (const id of rooms)
    assert.equal(latest.get(id), model.timeline(id).at(-1), id);
  assert.deepEqual(
    rooms.map((id) => latest.get(id)?.id),
    ["z", "only", undefined, undefined, "é", "first"],
  );
});
test("room previews follow edits, withdrawals and replacement snapshots", () => {
  const model = new Model();
  model.rooms.set("room", room("room"));
  model.put(message("old", "1"));
  model.put(message("new", "2"));
  assert.equal(model.latestByRoom().get("room")?.id, "new");
  model.put({ ...message("new", "2", "room", "2"), text: "edited" });
  assert.equal(model.latestByRoom().get("room")?.text, "edited");
  model.put({ ...message("new", "2", "room", "3"), deleted: true });
  model.put(message("new", "2"));
  assert.equal(model.latestByRoom().get("room")?.id, "old");
  model.batch({
    protocol_version: 1,
    cursor: "next",
    has_more: false,
    changes: [{ type: "room_removed", data: { room_id: "room" } }],
  });
  assert.equal(model.latestByRoom().size, 0);
  model.replace({
    protocol_version: 1,
    cursor: "reset",
    rooms: [room("room", "two")],
    messages: [message("fresh", "1")],
  });
  assert.equal(model.latestByRoom().get("room")?.id, "fresh");
  model.replace({ ...model.snapshot(), messages: [] });
  assert.equal(model.latestByRoom().size, 0);
});
test("room removal purges its history and quoted private text in other rooms", () => {
  const model = new Model();
  model.rooms.set("secret", room("secret"));
  model.rooms.set("room", room("room"));
  model.put(message("private", "1", "secret"));
  const quote: MessageQuote = {
    reference: { room_id: "secret", message_id: "private", revision: "1" },
    view_position: "1",
    excerpt: {
      author: user,
      text: "do not retain private text",
      created_at: "2026-10-08T10:00:00Z",
      revision: "1",
      membership_version: "one",
    },
  };
  model.put({ ...message("quote", "2"), quotes: [quote] });
  model.batch({
    protocol_version: 1,
    cursor: "next",
    has_more: false,
    changes: [{ type: "room_removed", data: { room_id: "secret" } }],
  });
  assert.equal(model.messages.has("private"), false);
  assert.equal(model.rooms.has("secret"), false);
  assert.equal(model.messages.get("quote")?.quotes?.[0].excerpt, null);
  assert.ok(!JSON.stringify(model.snapshot()).includes("do not retain"));
});
test("rejoin starts a new membership lifetime without prior cached room content", () => {
  const model = new Model();
  model.rooms.set("room", room("room"));
  model.put(message("old", "1"));
  model.batch({
    protocol_version: 1,
    cursor: "next",
    has_more: false,
    changes: [{ type: "room_upsert", data: room("room", "two") }],
  });
  assert.deepEqual(model.timeline("room"), []);
});
test("late upserts for a withdrawn room are ignored", () => {
  const model = new Model();
  model.batch({
    protocol_version: 1,
    cursor: "next",
    has_more: false,
    changes: [{ type: "message_upsert", data: message("unavailable", "1") }],
  });
  assert.equal(model.messages.size, 0);
});
test("room favorites update at the same public revision", () => {
  const model = new Model();
  model.rooms.set("room", room("room"));
  const update = room("room");
  update.read_state!.favorite = true;
  update.read_state!.favorite_revision = "8";
  model.batch({
    protocol_version: 1,
    cursor: "next",
    has_more: false,
    changes: [{ type: "room_upsert", data: update }],
  });
  assert.equal(model.rooms.get("room")?.read_state?.favorite, true);
});
