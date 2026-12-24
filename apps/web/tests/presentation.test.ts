import assert from "node:assert/strict";
import test from "node:test";
import type { Message } from "../src/protocol";
import { nt } from "../src/native-i18n.ts";
import { decorate, systemText } from "../src/presentation.ts";
test("workflow names and malformed slash input stay on the command path", () => {
  assert.equal(decorate("/hello-web-42 input"), undefined);
  assert.equal(decorate("/invalid!command"), undefined);
  assert.equal(decorate("/unknown_42 arg"), undefined);
  assert.equal(decorate("ordinary text"), "ordinary text");
  assert.equal(decorate("/me hello"), "_hello_");
});
test("system rows read like the desktop's", () => {
  const author = { username: "alice", display_name: "Alice" };
  const user = { username: "bob", display_name: "Bob" };
  const says = (system: unknown) =>
    systemText({ author, system, text: "" } as Message);
  assert.equal(
    says({ kind: "member_added", user }),
    "Alice added Bob to the channel",
  );
  assert.equal(
    says({ kind: "topic_changed", topic: "" }),
    "Alice " + nt("sys.topic_removed"),
  );
  for (const role of ["owner", "moderator", "member"])
    assert.doesNotMatch(says({ kind: "role_changed", user, role }), /sys\./);
});
