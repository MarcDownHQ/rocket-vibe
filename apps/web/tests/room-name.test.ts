import assert from "node:assert/strict";
import test from "node:test";
import type { User } from "../src/protocol";
import { roomName } from "../src/room-name.ts";

const person = (username: string, display_name: string) =>
  ({ id: username, username, display_name }) as User;
const me = person("alice", "Alice Martin");

test("a direct message is called after the other person", () => {
  const room = { kind: "direct", name: "Alice Martin / Bob" } as const;
  assert.equal(roomName(room, me), "Bob");
  assert.equal(roomName(room, me, person("bob", "Bob Durand")), "Bob Durand");
  assert.equal(roomName(room, me, person("bob", "")), "bob");
  assert.equal(roomName({ ...room, name: "carol / alice" }, me), "carol");
});

test("a name that is not a pair of people stays whole", () => {
  assert.equal(roomName({ kind: "direct", name: "Notes" }, me), "Notes");
  assert.equal(
    roomName({ kind: "direct", name: "Bob / Carol" }, me),
    "Bob / Carol",
  );
  assert.equal(
    roomName({ kind: "direct", name: "Alice Martin / Bob" }),
    "Alice Martin / Bob",
  );
  assert.equal(
    roomName({ kind: "channel", name: "a / alice" } as never, me),
    "a / alice",
  );
});
