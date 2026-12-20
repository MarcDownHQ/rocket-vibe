import assert from "node:assert/strict";
import { build } from "vite";
import { chromium } from "playwright";

function pdf() {
  const content = "1 0 0 rg 0 0 100 100 re f\n";
  let body = "%PDF-1.4\n";
  const offsets = [];
  for (const data of [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Resources << >> /Contents 4 0 R >>",
    "<< /Length " + content.length + " >>\nstream\n" + content + "endstream",
  ]) {
    offsets.push(body.length);
    body += offsets.length + " 0 obj\n" + data + "\nendobj\n";
  }
  const start = body.length;
  body += "xref\n0 5\n0000000000 65535 f \n";
  for (const offset of offsets)
    body += String(offset).padStart(10, "0") + " 00000 n \n";
  return (
    body + "trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n" + start + "\n%%EOF"
  );
}

const { output } = await build({
  logLevel: "error",
  build: { write: false, rollupOptions: { input: "tests/card-fixture.jsx" } },
});
const entry = output.find((item) => item.isEntry);
const browser = await chromium.launch();
try {
  const context = await browser.newContext();
  const page = await context.newPage();
  const errors = [],
    external = [];
  page.on("pageerror", (error) => {
    errors.push(error.message);
    console.error(error.message);
  });
  await context.route("**/*", (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://offline.invalid") {
      external.push(url.origin);
      return route.abort();
    }
    if (url.pathname === "/")
      return route.fulfill({
        contentType: "text/html",
        body:
          '<div id="root"></div><script type="module" src="/' +
          entry.fileName +
          '"></script>',
      });
    const data = output.find((o) => "/" + o.fileName === url.pathname);
    if (!data) return route.fulfill({ status: 404 });
    return route.fulfill({
      body: data.code ?? data.source,
      contentType: url.pathname.endsWith(".css")
        ? "text/css"
        : "text/javascript",
    });
  });
  await page.addInitScript((data) => {
    window.fixture = data;
  }, pdf());
  await page.goto("https://offline.invalid/");
  await page.waitForSelector(".x-post .x-text", { timeout: 8000 });
  const cards = page.locator(".x-post");
  assert.equal(await cards.count(), 2);
  assert.equal(
    await cards.first().getAttribute("href"),
    "https://x.com/old/status/123",
  );
  assert.equal(
    await cards.first().locator(".link-title").textContent(),
    "Example Author",
  );
  assert.equal(await cards.first().locator(".link-site").textContent(), "@new");
  assert.equal(
    await cards.first().locator(".x-text").textContent(),
    "A local preview",
  );
  assert.equal(
    await cards.first().locator(".x-media img").getAttribute("alt"),
    "picture",
  );
  assert.ok(await cards.last().locator(".link-description").isVisible());
  const canvas = page.locator(".pdf-first-page canvas");
  await canvas.waitFor({ timeout: 15000 });
  assert.deepEqual(
    await canvas.evaluate((c) => [
      ...c.getContext("2d").getImageData(10, 10, 1, 1).data,
    ]),
    [255, 0, 0, 255],
  );
  assert.deepEqual(await page.evaluate(() => window.downloads.sort()), [
    "small",
    "unreadable",
  ]);
  assert.equal(await page.locator(".pdf-card .file-top").count(), 4);
  assert.deepEqual(external, []);
  assert.deepEqual(errors, []);
  console.log("Message cards passed in Chromium");
} finally {
  await browser.close();
}
