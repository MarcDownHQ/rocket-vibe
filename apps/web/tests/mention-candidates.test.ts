import assert from "node:assert/strict";
import test from "node:test";
import { mentionCandidates } from "../src/mention-candidates.ts";

const user = (id: string, username: string, display_name = "") => ({
  id,
  username,
  display_name,
});
const names = (list: { username: string }[]) => list.map((u) => u.username);

test("a person known only to the server is offered", () => {
  const local = [user("1", "bob", "Bob Martin")];
  const remote = [user("9", "chris", "Christophe Durand")];
  assert.deepEqual(names(mentionCandidates("Chri", local, [])), []);
  assert.deepEqual(names(mentionCandidates("Chri", local, remote)), ["chris"]);
});

test("display names match without case or diacritics", () => {
  const remote = [
    user("1", "zz", "Chloé Zoebel"),
    user("2", "anais", "Anaïs Martin"),
  ];
  assert.deepEqual(names(mentionCandidates("chloe", [], remote)), ["zz"]);
  assert.deepEqual(names(mentionCandidates("ANAI", [], remote)), ["anais"]);
  assert.deepEqual(names(mentionCandidates("Zoé", [], remote)), ["zz"]);
});

test("local authors first, merged without duplicates, me and deleted left out", () => {
  const local = [
    user("2", "carla"),
    user("1", "me"),
    { ...user("3", "deleted-x"), deleted: true },
  ];
  const remote = [user("4", "camille"), user("2", "carla"), user("5", "cal")];
  assert.deepEqual(names(mentionCandidates("ca", local, remote, "1")), [
    "carla",
    "camille",
    "cal",
  ]);
});

test("username matches rank before display-name matches", () => {
  const remote = [
    user("1", "xavier", "Max Dupont"),
    user("2", "max"),
    user("3", "maxime"),
    user("4", "y", "Lumax"),
  ];
  assert.deepEqual(names(mentionCandidates("max", [], remote)), [
    "max",
    "maxime",
    "xavier",
    "y",
  ]);
});

test("special mentions come first only when they match", () => {
  const remote = [user("1", "alice"), user("2", "henri")];
  assert.deepEqual(names(mentionCandidates("", [], remote)), [
    "all",
    "here",
    "alice",
    "henri",
  ]);
  assert.deepEqual(names(mentionCandidates("a", [], remote)), ["all", "alice"]);
  assert.deepEqual(names(mentionCandidates("he", [], remote)), [
    "here",
    "henri",
  ]);
  assert.deepEqual(names(mentionCandidates("b", [], remote)), []);
});

test("the list stays short", () => {
  const remote = Array.from({ length: 30 }, (_, i) => user(String(i), "p" + i));
  assert.equal(mentionCandidates("p", [], remote).length, 8);
});
