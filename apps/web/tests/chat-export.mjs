import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdir, readFile } from "node:fs/promises";
import { chromium } from "playwright";
const base = process.env.RV_WEB_TEST_URL || "http://127.0.0.1:3417";
assert.ok(["localhost", "127.0.0.1"].includes(new URL(base).hostname));
const names = [
  process.env.RV_WEB_PROFILE_USER || "webprofile",
  process.env.RV_WEB_PROFILE_PEER || "webprofilepeer",
];
assert.ok(names.every((name) => name.startsWith("webprofile")));
const password = "web-client-disposable-password";
async function api(
  path,
  token,
  body,
  method = body === undefined ? "GET" : "POST",
  type = "application/json",
) {
  const raw = body instanceof Uint8Array;
  const response = await fetch(base + path, {
    method,
    headers: {
      ...(token ? { Authorization: "Bearer " + token } : {}),
      ...(body === undefined ? {} : { "Content-Type": type }),
    },
    body: body === undefined ? undefined : raw ? body : JSON.stringify(body),
  });
  const data = response.status === 204 ? undefined : await response.json();
  assert.ok(
    response.ok,
    path + " " + response.status + " " + JSON.stringify(data),
  );
  return data;
}
async function upload(token, room, bytes, mediaType, filename) {
  const slot = await api("/api/v1/uploads", token, {
    operation_id: crypto.randomUUID(),
    room_id: room,
    bytes: String(bytes.length),
    sha256: createHash("sha256").update(bytes).digest("hex"),
    media_type: mediaType,
    filename,
    encrypted: false,
  });
  await api(
    "/api/v1/uploads/" + slot.id + "/bytes",
    token,
    bytes,
    "PUT",
    mediaType,
  );
  return api("/api/v1/uploads/" + slot.id + "/complete", token, {
    operation_id: crypto.randomUUID(),
    content: {
      kind: "plain",
      markdown: "the notes",
      mentions: [],
      quotes: [],
      files: [slot.id],
    },
    reply_to: null,
  });
}
function zipEntries(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const end = bytes.length - 22;
  assert.equal(view.getUint32(end, true), 0x06054b50);
  const count = view.getUint16(end + 10, true);
  let at = view.getUint32(end + 16, true);
  const entries = new Map();
  for (let n = 0; n < count; n++) {
    assert.equal(view.getUint32(at, true), 0x02014b50);
    const size = view.getUint32(at + 20, true),
      length = view.getUint16(at + 28, true),
      skip = view.getUint16(at + 30, true) + view.getUint16(at + 32, true),
      local = view.getUint32(at + 42, true);
    const name = new TextDecoder().decode(
      bytes.subarray(at + 46, at + 46 + length),
    );
    const start =
      local +
      30 +
      view.getUint16(local + 26, true) +
      view.getUint16(local + 28, true);
    entries.set(name, bytes.subarray(start, start + size));
    at += 46 + length + skip;
  }
  return entries;
}
const accounts = [];
for (const username of names)
  accounts.push(
    await api("/api/v1/auth/login", undefined, { username, password }),
  );
const shown = (account) => account.user.display_name || account.user.username;
const tag = crypto.randomUUID().slice(0, 8);
const direct = await api("/api/v1/direct-messages", accounts[0].token, {
  user_id: accounts[1].user.id,
});
const room = await api("/api/v1/rooms", accounts[0].token, {
  name: "export-" + tag,
  private: true,
  operation_id: crypto.randomUUID(),
});
await api(
  "/api/v1/rooms/" + room.id + "/members/" + accounts[1].user.id,
  accounts[0].token,
  null,
);
const say = (account, text, root) =>
  api("/api/v1/rooms/" + room.id + "/messages", account.token, {
    operation_id: crypto.randomUUID(),
    text,
    ...(root ? { reply_to: root } : {}),
  });
const hello = await say(accounts[1], "Hello " + tag);
await say(accounts[0], "first line\nsecond line");
await say(accounts[0], "a reply " + tag, hello.id);
const notesName = "notes-" + tag + ".txt",
  notes = "export notes " + tag;
await upload(
  accounts[1].token,
  room.id,
  new TextEncoder().encode(notes),
  "text/plain",
  notesName,
);
const stamp = String.raw`\d\d/\d\d/\d{4}, \d\d:\d\d - `;
const browser = await chromium.launch({ headless: true });
const errors = [];
try {
  const context = await browser.newContext({
    locale: "en-US",
    viewport: { width: 1280, height: 800 },
    acceptDownloads: true,
  });
  const page = await context.newPage();
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(base);
  await page.getByLabel("Username").fill(names[0]);
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.locator('.room-row[data-room="' + room.id + '"]').click();
  await page.locator('[data-id="' + hello.id + '"]').waitFor();
  const choice = page.locator(".chat-export-dialog");
  await page.locator(".room-heading").click({ button: "right" });
  await page
    .getByRole("menuitem", { name: "Export chat", exact: true })
    .click();
  await choice.waitFor();
  const [text] = await Promise.all([
    page.waitForEvent("download"),
    choice.getByRole("button", { name: "Without media", exact: true }).click(),
  ]);
  assert.equal(
    text.suggestedFilename(),
    "WhatsApp Chat with export-" + tag + ".txt",
  );
  const lines = await readFile(await text.path(), "utf8");
  assert.match(
    lines,
    new RegExp(
      "^" +
        stamp +
        shown(accounts[0]) +
        " created the channel[^\n]*\n(" +
        stamp +
        "[^\n]*\n)*" +
        stamp +
        shown(accounts[1]) +
        ": Hello " +
        tag +
        "\n" +
        stamp +
        shown(accounts[0]) +
        ": first line\nsecond line\n" +
        stamp +
        shown(accounts[0]) +
        ": a reply " +
        tag +
        "\n" +
        stamp +
        shown(accounts[1]) +
        ": <Media omitted>\nthe notes\n$",
    ),
    lines,
  );
  await page.locator(".chat-export-progress").waitFor({ state: "detached" });
  console.log(
    "PASS the room header menu exports the whole room as WhatsApp text, thread replies inline",
  );
  await page.locator(".room-heading").click();
  const info = page.locator(".room-info-dialog");
  await info.getByRole("button", { name: "Export chat", exact: true }).click();
  await choice.waitFor();
  const [archive] = await Promise.all([
    page.waitForEvent("download"),
    choice.getByRole("button", { name: "Include media", exact: true }).click(),
  ]);
  assert.equal(
    archive.suggestedFilename(),
    "WhatsApp Chat with export-" + tag + ".zip",
  );
  const entries = zipEntries(
    new Uint8Array(await readFile(await archive.path())),
  );
  assert.deepEqual(
    [...entries.keys()].sort(),
    [notesName, "WhatsApp Chat with export-" + tag + ".txt"].sort(),
  );
  assert.equal(new TextDecoder().decode(entries.get(notesName)), notes);
  assert.match(
    new TextDecoder().decode(
      entries.get("WhatsApp Chat with export-" + tag + ".txt"),
    ),
    new RegExp(
      stamp +
        shown(accounts[1]) +
        ": " +
        notesName +
        " \\(file attached\\)\nthe notes\n$",
    ),
  );
  console.log(
    "PASS room information exports a zip with the text and the files at its root",
  );
  await page.mouse.click(4, 4);
  await info.waitFor({ state: "detached" });
  const broken = "**/api/v1/messages/" + hello.id + "/thread?**";
  await page.route(broken, (route) =>
    route.fulfill({
      status: 500,
      contentType: "application/json",
      body: '{"code":"internal"}',
    }),
  );
  await page.locator(".room-heading").click({ button: "right" });
  await page
    .getByRole("menuitem", { name: "Export chat", exact: true })
    .click();
  await choice
    .getByRole("button", { name: "Without media", exact: true })
    .click();
  const progress = page.locator(".chat-export-progress");
  await progress
    .locator(".chat-export-incomplete", { hasText: "The export is incomplete" })
    .waitFor();
  assert.match(
    await progress.locator(".chat-export-reasons").textContent(),
    /oldest messages are missing/,
  );
  const [partial] = await Promise.all([
    page.waitForEvent("download"),
    progress
      .getByRole("button", { name: "Keep the partial file", exact: true })
      .click(),
  ]);
  assert.equal(
    partial.suggestedFilename(),
    "WhatsApp Chat with export-" + tag + " (partial).txt",
  );
  const kept = await readFile(await partial.path(), "utf8");
  assert.ok(kept.includes(": Hello " + tag + "\n"));
  assert.ok(!kept.includes("a reply " + tag));
  await progress.waitFor({ state: "detached" });
  await page.unroute(broken);
  console.log(
    "PASS a failed page says why and keeps the partial file under a partial name",
  );
  await page.locator('.room-row[data-room="' + direct.id + '"]').click();
  await page
    .locator(".room-heading")
    .filter({ hasNotText: "export-" + tag })
    .waitFor();
  await page.locator(".room-heading").click();
  const card = page.locator(".user-profile-dialog");
  await card.getByRole("button", { name: "Export chat", exact: true }).click();
  await choice.waitFor();
  let downloaded = false;
  page.on("download", () => {
    downloaded = true;
  });
  await page.mouse.click(4, 4);
  await choice.waitFor({ state: "detached" });
  assert.equal(await page.locator(".chat-export-progress").count(), 0);
  assert.ok(await card.isVisible());
  await page.mouse.click(4, 4);
  await card.waitFor({ state: "detached" });
  assert.equal(downloaded, false);
  console.log(
    "PASS the DM profile offers the export and a click outside closes the choice with no export",
  );
  assert.deepEqual(errors, []);
  await context.close();
} catch (error) {
  await mkdir("../../.cache/web-shots", { recursive: true });
  for (const context of browser.contexts())
    for (const page of context.pages())
      await page
        .screenshot({
          path: "../../.cache/web-shots/chat-export-failure.png",
        })
        .catch(() => {});
  console.log(JSON.stringify({ errors }));
  throw error;
} finally {
  await browser.close();
  for (const account of accounts)
    await api("/api/v1/auth/logout", account.token, null).catch(() => {});
}
