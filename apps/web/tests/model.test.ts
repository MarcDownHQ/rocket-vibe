import { test } from "node:test";
import assert from "node:assert/strict";
import { Model, newer } from "../src/store.ts";
import type { Change, Message, Room, MessageQuote } from "../src/protocol.ts";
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
function* triples<T>(values: readonly T[]) {
  for (const a of values)
    for (const b of values) for (const c of values) yield [a, b, c];
}
test("room previews agree with the timeline for every mix of tied roots and replies", () => {
  const entries = [
    message("z", "9007199254740992"),
    message("é", "9007199254740993"),
    message("e\u0301", "9007199254740993"),
  ];
  for (const flags of triples([
    {},
    { deleted: true },
    { reply_to: "thread" },
    { reply_to: "thread", also_in_room: true },
  ])) {
    const messages = entries.map((item, i) => ({ ...item, ...flags[i] }));
    for (const order of [messages, messages.toReversed()]) {
      const model = new Model();
      for (const item of order) model.put(item);
      assert.equal(
        model.latestByRoom().get("room"),
        model.timeline("room").at(-1),
        JSON.stringify(order),
      );
    }
  }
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
const quoteOf = (source: Message): MessageQuote => ({
  reference: {
    room_id: source.room_id,
    message_id: source.id,
    revision: source.revision,
  },
  excerpt: {
    author: user,
    text: source.text,
    created_at: source.created_at,
    revision: source.revision,
    membership_version: "one",
    quotes: source.quotes,
  },
});
const upsert = (data: Message): Change => ({ type: "message_upsert", data });
const batch = (...changes: Change[]) => ({
  protocol_version: 1,
  cursor: "next",
  has_more: false,
  changes,
});
test("complete and interrupted quote batches agree with applying each change immediately", () => {
  const source = message("source", "1", "other");
  const parent = { ...message("parent", "2"), quotes: [quoteOf(source)] };
  const holder = {
    ...message("holder", "3", "room", "2"),
    quotes: [quoteOf(parent)],
  };
  const initial = {
    protocol_version: 1,
    cursor: "previous",
    rooms: [room("room"), room("other")],
    messages: [source, parent, holder],
  };
  const events: Record<string, Change> = {
    edit: upsert({ ...source, revision: "2" }),
    delete: upsert({ ...source, deleted: true }),
    refresh: upsert(holder),
    stale: upsert({
      ...holder,
      revision: "1",
      personal_star: { present: true, revision: "3" },
    }),
    remove: { type: "room_removed", data: { room_id: "other" } },
    rejoin: { type: "room_upsert", data: room("other", "two") },
  };
  for (const names of triples(Object.keys(events))) {
    const changes = names.map((name) => events[name]);
    const immediate = new Model();
    immediate.replace(structuredClone(initial));
    for (const change of structuredClone(changes)) {
      if (change.type === "message_upsert") {
        if (immediate.rooms.has(change.data.room_id))
          immediate.put(change.data);
      } else immediate.batch(batch(change));
    }
    for (const interrupted of [false, true]) {
      const model = new Model();
      model.replace(structuredClone(initial));
      const input = batch(...structuredClone(changes));
      if (interrupted) {
        input.changes.push(
          upsert({ ...holder, revision: "invalid" }),
          upsert(message("unreachable", "4")),
        );
        assert.throws(() => model.batch(input), SyntaxError);
      } else model.batch(input);
      assert.deepEqual(
        model.snapshot(),
        {
          ...immediate.snapshot(),
          cursor: interrupted ? initial.cursor : input.cursor,
        },
        names.join(", "),
      );
    }
  }
});
test("a batch of edits checks unrelated messages for quotes once", () => {
  const model = new Model();
  model.rooms.set("room", room("room"));
  model.put(message("source", "1"));
  let visits = 0;
  model.messages.set("unrelated", {
    ...message("unrelated", "2"),
    get quotes() {
      visits++;
      return undefined;
    },
  });
  model.batch(
    batch(
      upsert(message("source", "1", "room", "2")),
      upsert(message("source", "1", "room", "3")),
    ),
  );
  assert.equal(visits, 1);
});
test("nested quotes follow the last edit relative to each accepted refresh", () => {
  const model = new Model();
  model.rooms.set("room", room("room"));
  const a = message("a", "1"),
    b = message("b", "2");
  const nested = quoteOf({
    ...message("parent", "3"),
    quotes: [quoteOf(a), quoteOf(b)],
  });
  const holder = { ...message("holder", "4", "room", "4"), quotes: [nested] };
  model.put(a);
  model.put(b);
  model.put(holder);
  model.put({ ...holder, id: "untouched" });
  model.batch(
    batch(
      upsert({ ...a, revision: "2" }),
      upsert({ ...b, revision: "2" }),
      upsert(holder),
      upsert({ ...b, revision: "3" }),
      upsert({
        ...holder,
        revision: "3",
        personal_star: { present: true, revision: "8" },
      }),
    ),
  );
  const excerpts = (id: string) =>
    model.messages
      .get(id)
      ?.quotes?.[0].excerpt?.quotes?.map((q) => q.excerpt?.text ?? null);
  assert.deepEqual(excerpts("holder"), ["a", null]);
  assert.deepEqual(excerpts("untouched"), [null, null]);
  assert.equal(model.messages.get("holder")?.personal_star?.present, true);
  assert.equal(nested.excerpt?.quotes?.[1].excerpt?.text, "b");
});
test("a same-revision deletion invalidates even its own freshly written quote", () => {
  const model = new Model();
  model.rooms.set("room", room("room"));
  const source = message("source", "1");
  model.put(source);
  model.batch(
    batch(
      upsert({ ...source, deleted: true, quotes: [quoteOf(source)] }),
      upsert({ ...message("later", "2"), quotes: [quoteOf(source)] }),
    ),
  );
  assert.equal(model.messages.get("source")?.quotes?.[0].excerpt, null);
  assert.equal(
    model.messages.get("later")?.quotes?.[0].excerpt?.text,
    "source",
  );
});
test("membership changes purge earlier quotes and preserve later refreshes", () => {
  const model = new Model();
  model.rooms.set("room", room("room"));
  model.rooms.set("other", room("other"));
  const a = message("a", "1"),
    b = message("b", "2", "other");
  const holder = {
    ...message("holder", "3"),
    quotes: [quoteOf(a), quoteOf(b)],
  };
  model.put(a);
  model.put(b);
  model.put(holder);
  const refreshed = { ...b, text: "new membership" };
  model.batch(
    batch(
      upsert({ ...a, revision: "2" }),
      { type: "room_upsert", data: room("other", "two") },
      upsert(refreshed),
      { type: "room_removed", data: { room_id: "other" } },
      upsert({ ...b, revision: "3" }),
      { type: "room_upsert", data: room("other", "three") },
      upsert(refreshed),
      upsert({ ...holder, id: "later", quotes: [quoteOf(refreshed)] }),
    ),
  );
  assert.equal(model.roomLifetime("other"), 2);
  assert.deepEqual(
    model.messages.get("holder")?.quotes?.map((q) => q.excerpt),
    [null, null],
  );
  assert.equal(
    model.messages.get("later")?.quotes?.[0].excerpt?.text,
    refreshed.text,
  );
  assert.equal(model.messages.get("b")?.revision, "1");
});
test("a failed batch redacts applied edits before throwing and leaves the cursor behind", () => {
  const model = new Model();
  model.rooms.set("room", room("room"));
  model.cursor = "previous";
  const source = message("source", "1"),
    other = message("other", "2");
  model.put(source);
  model.put(other);
  model.put({
    ...message("holder", "3"),
    quotes: [quoteOf(source), quoteOf(other)],
  });
  assert.throws(
    () =>
      model.batch(
        batch(
          upsert({ ...source, revision: "2" }),
          upsert({ ...other, revision: "invalid" }),
        ),
      ),
    SyntaxError,
  );
  assert.equal(model.cursor, "previous");
  const quotes = () => model.messages.get("holder")?.quotes;
  assert.equal(quotes()?.[0].excerpt, null);
  assert.ok(quotes()?.[1].excerpt);
  model.put({ ...other, revision: "2" });
  assert.equal(quotes()?.[1].excerpt, null);
});
test("a refresh after the last edit retains its shared quotes until the next edit", () => {
  const model = new Model();
  model.rooms.set("room", room("room"));
  const source = message("source", "1");
  const holder = { ...message("holder", "2"), quotes: [quoteOf(source)] };
  model.put(source);
  model.batch(batch(upsert({ ...source, revision: "2" }), upsert(holder)));
  assert.equal(model.messages.get("holder")?.quotes, holder.quotes);
  holder.quotes.push(quoteOf(source));
  model.batch(batch(upsert({ ...source, revision: "3" })));
  assert.deepEqual(
    model.messages.get("holder")?.quotes?.map((q) => q.excerpt),
    [null, null],
  );
  assert.ok(holder.quotes[0].excerpt);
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
