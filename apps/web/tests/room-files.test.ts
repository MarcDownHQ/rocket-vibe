import { test } from "node:test";
import assert from "node:assert/strict";
import {
  fileKind,
  messageFiles,
  roomFiles,
  serverPage,
  localPage,
  mergeFiles,
  fetchRoomFiles,
  filesPath,
  isMedia,
  ROOM_FILES_LIMIT,
} from "../src/room-files.ts";
import type { FileDescriptor, Message, SearchPage } from "../src/protocol.ts";

const alice = { id: "u1", username: "alice", display_name: "Alice" };
const bob = { id: "u2", username: "bob", display_name: "" };
const file = (
  id: string,
  media_type: string,
  extra: Partial<FileDescriptor> = {},
): FileDescriptor => ({
  id,
  media_type,
  bytes: "2048",
  encrypted: false,
  filename: id + ".bin",
  room_id: "r",
  sha256: "0".repeat(64),
  ...extra,
});
const message = (
  id: string,
  position: number,
  files: FileDescriptor[],
  extra: Partial<Message> = {},
): Message => ({
  id,
  room_id: "r",
  author: alice,
  text: "",
  position: String(position),
  revision: "1",
  created_at: new Date(Date.UTC(2026, 11, 1, 0, position)).toISOString(),
  files,
  ...extra,
});

test("kinds come from the media type, svg stays a file", () => {
  assert.equal(fileKind("image/png"), "image");
  assert.equal(fileKind("IMAGE/JPEG"), "image");
  assert.equal(fileKind("image/svg+xml"), "file");
  assert.equal(fileKind("video/mp4"), "video");
  assert.equal(fileKind("audio/ogg"), "audio");
  assert.equal(fileKind("application/pdf"), "file");
  assert.equal(fileKind(""), "file");
  assert.equal(fileKind("application/octet-stream", "annexe.mp4"), "video");
  assert.equal(fileKind("", "voice.opus"), "audio");
  assert.equal(fileKind("application/zip", "clip.mp4"), "file");
});

test("a message maps to one item per file, with its author and time", () => {
  const items = messageFiles(
    message("m1", 3, [
      file("a", "image/png"),
      file("b", "application/pdf", { filename: null, bytes: "x" }),
    ]),
  );
  assert.deepEqual(
    items.map(({ id, messageId, name, mime, kind, size, author }) => ({
      id,
      messageId,
      name,
      mime,
      kind,
      size,
      author,
    })),
    [
      {
        id: "a",
        messageId: "m1",
        name: "a.bin",
        mime: "image/png",
        kind: "image",
        size: 2048,
        author: "Alice",
      },
      {
        id: "b",
        messageId: "m1",
        name: "application/pdf",
        mime: "application/pdf",
        kind: "file",
        size: null,
        author: "Alice",
      },
    ],
  );
  assert.equal(items[0].ts, Date.UTC(2026, 11, 1, 0, 3));
  assert.equal(items[0].source.id, "a");
  assert.ok(isMedia(items[0]) && !isMedia(items[1]));
  assert.equal(
    messageFiles(message("m2", 1, [file("c", "image/png")], { author: bob }))[0]
      .author,
    "bob",
  );
});

test("deleted, system and empty messages carry nothing", () => {
  assert.deepEqual(
    roomFiles([
      message("d", 1, [file("x", "image/png")], { deleted: true }),
      message("s", 2, [file("y", "image/png")], {
        system: { kind: "room_created" } as unknown as Message["system"],
      }),
      message("e", 3, []),
      message("n", 4, [], { files: undefined }),
    ]),
    [],
  );
});

test("items are newest first by position", () => {
  const items = roomFiles([
    message("old", 2, [file("o", "image/png")]),
    message("new", 10, [file("n1", "video/mp4"), file("n2", "audio/ogg")]),
    message("mid", 9, [file("m", "text/plain")]),
  ]);
  assert.deepEqual(
    items.map((item) => item.id),
    ["n1", "n2", "m", "o"],
  );
});

test("a server page pages on from its last message's position", () => {
  const page: SearchPage = {
    membership_version: "1",
    has_more: true,
    messages: [
      message("m9", 9, [file("a", "image/png")]),
      message("m4", 4, [file("b", "application/zip")]),
    ],
  };
  const mapped = serverPage(page);
  assert.equal(mapped.next, "4");
  assert.deepEqual(
    mapped.files.map((item) => item.id),
    ["a", "b"],
  );
  assert.equal(serverPage({ ...page, has_more: false }).next, null);
  assert.equal(
    serverPage({ membership_version: "1", has_more: true, messages: [] }).next,
    null,
  );
});

test("the listing path carries the cursor and the page size", () => {
  assert.equal(
    filesPath("room/1", null),
    "/api/v1/rooms/room%2F1/files?limit=" + ROOM_FILES_LIMIT,
  );
  assert.equal(
    filesPath("r", "12"),
    "/api/v1/rooms/r/files?limit=" + ROOM_FILES_LIMIT + "&before=12",
  );
});

test("a local page keeps the room's own messages, in one page", () => {
  const page = localPage(
    [
      message("a", 1, [file("x", "image/png")]),
      message("b", 2, [file("y", "image/png")], { room_id: "other" }),
    ],
    "r",
  );
  assert.deepEqual(
    page.files.map((item) => item.id),
    ["x"],
  );
  assert.equal(page.next, null);
});

test("merging pages drops files already shown", () => {
  const first = roomFiles([message("a", 2, [file("x", "image/png")])]);
  const second = roomFiles([
    message("a", 2, [file("x", "image/png")]),
    message("b", 1, [file("y", "audio/ogg")]),
  ]);
  assert.deepEqual(
    mergeFiles(first, second).map((item) => item.id),
    ["x", "y"],
  );
});

test("the source follows the capability and the room's encryption", async () => {
  const requested: string[] = [];
  const local = [message("l", 1, [file("local", "image/png")])];
  const source = (encrypted: boolean, listing: boolean) => ({
    encrypted,
    listing,
    request: async (path: string): Promise<SearchPage> => {
      requested.push(path);
      return {
        membership_version: "1",
        has_more: requested.length < 2,
        messages: [
          message("s" + requested.length, 10 - requested.length, [
            file("server" + requested.length, "video/mp4"),
          ]),
        ],
      };
    },
    local: () => local,
  });
  const first = await fetchRoomFiles("r", null, source(false, true));
  assert.deepEqual(
    first.files.map((item) => item.id),
    ["server1"],
  );
  assert.equal(first.next, "9");
  const second = await fetchRoomFiles("r", first.next, source(false, true));
  assert.equal(second.next, null);
  assert.deepEqual(requested, [
    "/api/v1/rooms/r/files?limit=50",
    "/api/v1/rooms/r/files?limit=50&before=9",
  ]);
  for (const [encrypted, listing] of [
    [true, true],
    [false, false],
  ]) {
    const page = await fetchRoomFiles("r", null, source(encrypted, listing));
    assert.deepEqual(
      page.files.map((item) => item.id),
      ["local"],
    );
    assert.equal(page.next, null);
  }
  assert.equal(requested.length, 2);
});
