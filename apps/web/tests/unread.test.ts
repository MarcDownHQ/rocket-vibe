import assert from "node:assert/strict";
import test from "node:test";
import type { Room } from "../src/protocol";
import { END_SLACK, endGap } from "../src/follow-end.ts";
import { badgeText, roomMentions, roomUnread } from "../src/unread.ts";

const room = (read_state?: Partial<Room["read_state"]>) =>
  ({ read_state }) as Room;

test("a room counts its own messages, never its threads' replies", () => {
  assert.equal(roomUnread(room({ unread_roots: "2", unread_replies: "7" })), 2);
  assert.equal(roomUnread(room({ unread_roots: "0", unread_replies: "7" })), 0);
  assert.equal(roomUnread(room()), 0);
});

test("direct and group mentions share one badge", () => {
  assert.equal(roomMentions(room({ mentions: "1", group_mentions: "2" })), 3);
  assert.equal(roomMentions(room()), 0);
  assert.equal(badgeText(4), "4");
  assert.equal(badgeText(4, 1), "@4");
  assert.equal(badgeText(120, 1), "@99+");
});

test("the end of a timeline allows a small gap", () => {
  const at = (scrollTop: number) =>
    endGap({ scrollHeight: 1000, clientHeight: 400, scrollTop });
  assert.equal(at(600), 0);
  assert.ok(at(520) <= END_SLACK);
  assert.ok(at(294) > END_SLACK);
});
