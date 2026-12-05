import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdir } from "node:fs/promises";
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
      markdown: filename,
      mentions: [],
      quotes: [],
      files: [slot.id],
    },
    reply_to: null,
  });
}
const accounts = [];
for (const username of names)
  accounts.push(
    await api("/api/v1/auth/login", undefined, { username, password }),
  );
const tag = crypto.randomUUID().slice(0, 8);
const direct = await api("/api/v1/direct-messages", accounts[0].token, {
  user_id: accounts[1].user.id,
});
const empty = await api("/api/v1/rooms", accounts[0].token, {
  name: "gallery-" + tag,
  private: true,
  operation_id: crypto.randomUUID(),
});
const picture = new Uint8Array(
  Buffer.from(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
    "base64",
  ),
);
const imageName = "gallery-" + tag + ".png",
  textName = "notes-" + tag + ".txt";
const imageMessage = await upload(
  accounts[1].token,
  direct.id,
  picture,
  "image/png",
  imageName,
);
const textMessage = await upload(
  accounts[1].token,
  direct.id,
  new TextEncoder().encode("gallery notes " + tag),
  "text/plain",
  textName,
);
await api("/api/v1/rooms/" + direct.id + "/messages", accounts[1].token, {
  operation_id: crypto.randomUUID(),
  text: "no file " + tag,
});
const first = await api(
  "/api/v1/rooms/" + direct.id + "/files?limit=1",
  accounts[0].token,
);
assert.equal(first.messages.length, 1);
assert.equal(first.messages[0].id, textMessage.id);
assert.equal(first.has_more, true);
const second = await api(
  "/api/v1/rooms/" +
    direct.id +
    "/files?limit=1&before=" +
    first.messages[0].position,
  accounts[0].token,
);
assert.equal(second.messages[0].id, imageMessage.id);
console.log("PASS room files pages its messages with files, newest first");
const imageId = imageMessage.files[0].id,
  textId = textMessage.files[0].id;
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
  await page.locator('.room-row[data-room="' + direct.id + '"]').click();
  await page.locator('[data-id="' + textMessage.id + '"]').waitFor();
  const gallery = page.locator(".media-gallery-dialog");
  await page.locator(".room-heading").click();
  const card = page.locator(".user-profile-dialog");
  await card
    .getByRole("button", { name: "Media and files", exact: true })
    .click();
  await gallery.waitFor();
  const cell = gallery.locator('[data-gallery-file="' + imageId + '"]');
  await cell.locator("img.image-attachment").waitFor();
  assert.equal(
    await gallery
      .locator('.media-gallery-grid [data-gallery-file="' + textId + '"]')
      .count(),
    0,
  );
  await cell.locator(".image-frame").click();
  const viewer = page.locator(".image-dialog");
  await viewer.locator("img.image-viewer").waitFor();
  await page.keyboard.press("Escape");
  await viewer.waitFor({ state: "detached" });
  assert.ok(await gallery.isVisible());
  console.log(
    "PASS the DM profile opens the gallery and a picture opens the viewer",
  );
  await gallery.getByRole("tab", { name: "Files", exact: true }).click();
  const row = gallery.locator(
    '.media-gallery-file[data-gallery-file="' + textId + '"]',
  );
  await row.waitFor();
  assert.equal(await row.locator(".file-title").textContent(), textName);
  assert.equal(
    await gallery
      .locator('.media-gallery-files [data-gallery-file="' + imageId + '"]')
      .count(),
    0,
  );
  const [download] = await Promise.all([
    page.waitForEvent("download"),
    row.getByRole("button", { name: "Open", exact: true }).click(),
  ]);
  assert.equal(download.suggestedFilename(), textName);
  console.log(
    "PASS the Files tab lists the document and opens it through the timeline's download",
  );
  await page.mouse.click(4, 4);
  await gallery.waitFor({ state: "detached" });
  assert.ok(await card.isVisible());
  await page.mouse.click(4, 4);
  await card.waitFor({ state: "detached" });
  console.log(
    "PASS a click outside closes the gallery, then the card under it",
  );
  await page.locator(".room-heading").click({ button: "right" });
  await page
    .getByRole("menuitem", { name: "Media and files", exact: true })
    .click();
  await gallery.locator('[data-gallery-file="' + imageId + '"]').waitFor();
  await page.keyboard.press("Escape");
  await gallery.waitFor({ state: "detached" });
  console.log("PASS the room header menu opens the gallery");
  await page.locator('.room-row[data-room="' + empty.id + '"]').click();
  await page.locator(".room-heading").filter({ hasText: empty.name }).waitFor();
  await page.locator(".room-heading").click();
  const info = page.locator(".room-info-dialog");
  await info
    .getByRole("button", { name: "Media and files", exact: true })
    .click();
  await gallery
    .locator(".media-gallery-empty", { hasText: "No media" })
    .waitFor();
  await gallery.getByRole("tab", { name: "Files", exact: true }).click();
  await gallery
    .locator(".media-gallery-empty", { hasText: "No files" })
    .waitFor();
  await page.mouse.click(4, 4);
  await gallery.waitFor({ state: "detached" });
  console.log(
    "PASS room information opens the gallery and an empty room says so",
  );
  assert.deepEqual(errors, []);
  await context.close();
} catch (error) {
  await mkdir("../../.cache/web-shots", { recursive: true });
  for (const context of browser.contexts())
    for (const page of context.pages())
      await page
        .screenshot({
          path: "../../.cache/web-shots/media-gallery-failure.png",
        })
        .catch(() => {});
  console.log(JSON.stringify({ errors }));
  throw error;
} finally {
  await browser.close();
  for (const account of accounts)
    await api("/api/v1/auth/logout", account.token, null).catch(() => {});
}
