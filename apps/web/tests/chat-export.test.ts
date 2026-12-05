process.env.TZ = "Europe/Paris";
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  MediaNames,
  exportName,
  fileKind,
  fromMessage,
  historyPath,
  roomHistory,
  safeName,
  startMissing,
  threadPath,
  writeExport,
  type ExportMessage,
  type ExportProgress,
} from "../src/chat-export.ts";
import type {
  FileDescriptor,
  Message,
  MessagePage,
  ThreadPage,
} from "../src/protocol.ts";

const at = (h: number, m: number) => Date.UTC(2026, 11, 5, h - 1, m);
const line = (
  id: string,
  ts: number,
  author: string,
  text: string,
  extra: Partial<ExportMessage> = {},
): ExportMessage => ({ id, ts, author, text, files: [], ...extra });
const descriptor = (
  id: string,
  media_type: string,
  filename: string | null = null,
): FileDescriptor => ({
  id,
  media_type,
  filename,
  bytes: "10",
  encrypted: false,
  room_id: "r",
  sha256: "0".repeat(64),
});

test("the golden export matches the WhatsApp engine byte for byte", async () => {
  const photo = descriptor("f1", "image/jpeg"),
    video = descriptor("f2", "video/mp4");
  const messages: ExportMessage[] = [
    line("1", at(14, 3), "Alice Martin", "Hello"),
    line(
      "2",
      at(14, 4),
      "Bob",
      "first line\r\nsecond line of the same message",
    ),
    line("3", at(14, 5), "Alice Martin", "caption of the picture", {
      files: [{ kind: "image", mime: "image/jpeg", name: "", source: photo }],
    }),
    line("4", at(14, 6), "Bob", "", {
      files: [{ kind: "video", mime: "video/mp4", name: "", source: video }],
    }),
    line("5", at(14, 7), "Alice Martin", "", { deleted: true }),
    line("6", at(14, 8), "Bob", "", { system: 'Bob created the group "Team"' }),
    line("7", at(14, 9), "Bob", "", { system: "Bob added Alice Martin" }),
    line("8", at(14, 10), "Bob", ""),
    line("9", at(14, 11), "Me Myself", "mine"),
  ];
  const asked: string[] = [];
  const { text, missing } = await writeExport(messages, async (file, name) => {
    asked.push(name);
    return file.source.id === "f1";
  });
  assert.equal(
    text,
    "05/12/2026, 14:03 - Alice Martin: Hello\n" +
      "05/12/2026, 14:04 - Bob: first line\n" +
      "second line of the same message\n" +
      "05/12/2026, 14:05 - Alice Martin: IMG-20261205-WA0001.jpg (file attached)\n" +
      "caption of the picture\n" +
      "05/12/2026, 14:06 - Bob: <Media omitted>\n" +
      "05/12/2026, 14:07 - Alice Martin: This message was deleted\n" +
      '05/12/2026, 14:08 - Bob created the group "Team"\n' +
      "05/12/2026, 14:09 - Bob added Alice Martin\n" +
      "05/12/2026, 14:11 - Me Myself: mine\n",
  );
  assert.equal(missing, 1);
  assert.deepEqual(asked, [
    "IMG-20261205-WA0001.jpg",
    "VID-20261205-WA0002.mp4",
  ]);
  const plain = await writeExport(messages, null);
  assert.match(
    plain.text,
    /14:05 - Alice Martin: <Media omitted>\ncaption of the picture\n/,
  );
  assert.equal(plain.missing, 0);
});

test("media names count in order and never repeat", () => {
  const files = new MediaNames();
  assert.equal(
    files.next("image", "image/jpeg", "", "20261205"),
    "IMG-20261205-WA0001.jpg",
  );
  assert.equal(
    files.next("voice", "audio/ogg; codecs=opus", "", "20261205"),
    "PTT-20261205-WA0002.ogg",
  );
  assert.equal(
    files.next("document", "application/pdf", "report.pdf", "20261205"),
    "report.pdf",
  );
  assert.equal(
    files.next("document", "application/pdf", "report.pdf", "20261206"),
    "report (2).pdf",
  );
  assert.equal(
    files.next("document", "application/pdf", "", "20261206"),
    "DOC-20261206-WA0003.pdf",
  );
  assert.equal(
    files.next("gif", "video/mp4", "", "20261206"),
    "VID-20261206-WA0004.mp4",
  );
  assert.equal(
    files.next("sticker", "image/webp", "", "20261206"),
    "STK-20261206-WA0005.webp",
  );
  assert.equal(
    files.next("audio", "audio/mpeg", "", "20261206"),
    "AUD-20261206-WA0006.mp3",
  );
  assert.equal(
    files.next("document", "", "a/b:c.txt", "20261206"),
    "a_b_c.txt",
  );
  const gone = files.next("image", "image/jpeg", "", "20261207");
  files.undo(gone);
  assert.equal(
    files.next("image", "image/jpeg", "", "20261207"),
    "IMG-20261207-WA0007.jpg",
  );
  assert.equal(
    files.next("image", "image/heic", "shot.heic", "20261207"),
    "IMG-20261207-WA0008.heic",
  );
});

test("names are safe on every file system", () => {
  assert.equal(safeName('Team: "A/B"?'), "Team_ _A_B__");
  assert.equal(safeName(" ..hidden. "), "hidden");
  assert.equal(safeName("..."), "chat");
  assert.equal(Array.from(safeName("é".repeat(300))).length, 120);
  assert.equal(exportName("Team", false, false), "WhatsApp Chat with Team.txt");
  assert.equal(
    exportName("A/B", true, true),
    "WhatsApp Chat with A_B (partial).zip",
  );
});

const alice = { id: "u1", username: "alice", display_name: "Alice" };
const bob = { id: "u2", username: "bob", display_name: "" };
const message = (
  id: string,
  position: number,
  extra: Partial<Message> = {},
): Message => ({
  id,
  room_id: "r",
  author: alice,
  text: "m" + id,
  position: String(position),
  revision: "1",
  created_at: new Date(at(10, 0) + position * 60000).toISOString(),
  ...extra,
});

test("Vibez messages map to export lines as the timeline shows them", () => {
  assert.equal(
    fileKind(descriptor("a", "audio/webm", "voice-1.webm")),
    "voice",
  );
  assert.equal(fileKind(descriptor("a", "audio/mpeg", "song.mp3")), "audio");
  assert.equal(fileKind(descriptor("a", "image/svg+xml", "x.svg")), "document");
  assert.equal(fileKind(descriptor("a", "video/webm", "v.webm")), "video");
  const mapped = fromMessage(
    message("1", 1, {
      author: bob,
      files: [descriptor("f", "image/png", "p.png")],
    }),
  );
  assert.equal(mapped.author, "bob");
  assert.equal(mapped.files[0].kind, "image");
  const deleted = fromMessage(
    message("2", 2, {
      deleted: true,
      text: "gone",
      files: [descriptor("f", "image/png")],
    }),
  );
  assert.equal(deleted.deleted, true);
  assert.deepEqual(deleted.files, []);
  const system = fromMessage(
    message("3", 3, { system: { kind: "member_joined" } }),
  );
  assert.ok(system.system?.startsWith("Alice "));
});

test("a message with several files gives one line per file, the text with the first", async () => {
  const { text } = await writeExport(
    [
      line("1", at(9, 0), "Alice", "two pictures", {
        files: [
          {
            kind: "image",
            mime: "image/png",
            name: "a.png",
            source: descriptor("a", "image/png"),
          },
          {
            kind: "document",
            mime: "application/pdf",
            name: "b.pdf",
            source: descriptor("b", "application/pdf"),
          },
        ],
      }),
    ],
    async () => true,
  );
  assert.equal(
    text,
    "05/12/2026, 09:00 - Alice: IMG-20261205-WA0001.png (file attached)\ntwo pictures\n" +
      "05/12/2026, 09:00 - Alice: b.pdf (file attached)\n",
  );
});

function server(
  roots: Message[],
  threads: Record<string, Message[]>,
  fail?: string,
) {
  const asked: string[] = [];
  let limited = false;
  const request = async <T>(path: string): Promise<T> => {
    asked.push(path);
    if (fail && path.includes(fail))
      throw Object.assign(new Error("boom"), { status: 500 });
    if (!limited && path.includes("before=")) {
      limited = true;
      throw Object.assign(new Error("slow down"), {
        status: 429,
        retryAfter: 2,
      });
    }
    const url = new URL(path, "http://x");
    const before = BigInt(
      url.searchParams.get("before") ?? "9223372036854775807",
    );
    const limit = Number(url.searchParams.get("limit"));
    const thread = path.match(/messages\/([^/]+)\/thread/)?.[1];
    const pool = (thread ? threads[thread] : roots)
      .filter((m) => BigInt(m.position) < before)
      .sort((a, b) => Number(b.position) - Number(a.position));
    const page = pool.slice(0, limit);
    return (
      thread
        ? ({
            messages: page,
            has_more: pool.length > limit,
            root: roots.find((r) => r.id === thread)!,
            read_state: {},
          } as unknown as ThreadPage)
        : ({ messages: page, has_more: pool.length > limit } as MessagePage)
    ) as T;
  };
  return { asked, request };
}

test("the whole history is paged backwards, thread replies included", async () => {
  const roots = Array.from({ length: 250 }, (_, i) =>
    message("r" + i, i * 2 + 1),
  );
  roots[10].thread = { replies: "120" };
  const replies = Array.from({ length: 120 }, (_, i) =>
    message("t" + i, 30 + i * 2, { reply_to: "r10" }),
  );
  const { asked, request } = server(roots, { r10: replies });
  const seen: ExportProgress[] = [];
  const waits: number[] = [];
  const history = await roomHistory("r", {
    request,
    signal: new AbortController().signal,
    progress: (state) => seen.push(state),
    wait: async (ms) => {
      waits.push(ms);
    },
  });
  assert.equal(history.complete, true);
  assert.equal(history.messages.length, 370);
  assert.deepEqual(
    history.messages.map((m) => Number(m.position)),
    [...history.messages.map((m) => Number(m.position))].sort((a, b) => a - b),
  );
  assert.equal(history.messages[0].id, "r0");
  assert.deepEqual(waits, [2000]);
  assert.equal(asked[0], historyPath("r", null));
  assert.equal(asked.filter((p) => p.startsWith("/api/v1/rooms/")).length, 4);
  assert.ok(asked.includes(threadPath("r10", null)));
  assert.equal(asked.filter((p) => p.includes("/thread")).length, 2);
  assert.equal(seen.at(-1)?.messages, 370);
  assert.equal(seen.at(-1)?.oldest, Date.parse(roots[0].created_at));
});

test("a failing page keeps what was read and says it is incomplete", async () => {
  const roots = Array.from({ length: 150 }, (_, i) => message("r" + i, i + 1));
  const { request } = server(roots, {}, "before=51");
  const history = await roomHistory("r", {
    request,
    signal: new AbortController().signal,
    progress: () => {},
    wait: async () => {},
  });
  assert.equal(history.complete, false);
  assert.equal(history.messages.length, 100);
  assert.equal(history.messages[0].id, "r50");
});

test("cancelling stops the paging", async () => {
  const controller = new AbortController();
  const roots = Array.from({ length: 300 }, (_, i) => message("r" + i, i + 1));
  const { request } = server(roots, {});
  await assert.rejects(
    roomHistory("r", {
      request,
      signal: controller.signal,
      progress: (state) => {
        if (state.messages >= 100) controller.abort();
      },
      wait: async () => {},
    }),
  );
});

test("an encrypted room joined late without older clear history is partial", () => {
  const created = message("c", 1, {
    author: bob,
    system: { kind: "room_created", name: "x" },
    created_at: new Date(at(8, 0)).toISOString(),
  });
  const joined = message("j", 2, {
    author: bob,
    system: { kind: "member_added", user: alice },
    created_at: new Date(at(9, 0)).toISOString(),
  });
  assert.equal(startMissing([created, joined], "u1", at(9, 30)), true);
  assert.equal(startMissing([created, joined], "u1", at(8, 30)), false);
  assert.equal(startMissing([created], "u2", at(9, 30)), false);
  const together = message("k", 2, {
    author: bob,
    system: { kind: "member_added", user: alice },
    created_at: new Date(at(8, 0) + 2000).toISOString(),
  });
  assert.equal(startMissing([created, together], "u1", at(9, 30)), false);
});
