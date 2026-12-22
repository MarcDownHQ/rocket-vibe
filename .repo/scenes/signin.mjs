import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join, normalize, resolve } from "node:path";
import { createRequire } from "node:module";

const root = resolve(process.argv[2] ?? ".");
const capture = process.argv.includes("--capture");
const dist = join(root, "apps/web/dist");
const { chromium } = createRequire(join(root, "apps/web/package.json"))("playwright");
const types = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".webmanifest": "application/manifest+json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ttf": "font/ttf",
  ".woff2": "font/woff2",
  ".wasm": "application/wasm",
  ".ogg": "audio/ogg",
};

const server = createServer(async (request, response) => {
  const path = new URL(request.url, "http://scene").pathname;
  if (path.startsWith("/api/")) {
    response.writeHead(401, { "content-type": "application/json" });
    response.end(JSON.stringify({ code: "unauthenticated", request_id: "scene" }));
    return;
  }
  const file = normalize(join(dist, path === "/" ? "index.html" : path));
  try {
    if (!file.startsWith(dist)) throw new Error("outside dist");
    const body = await readFile(file);
    response.writeHead(200, { "content-type": types[extname(file)] ?? "application/octet-stream" });
    response.end(body);
  } catch {
    response.writeHead(200, { "content-type": "text/html" });
    response.end(await readFile(join(dist, "index.html")));
  }
});
await new Promise((ready) => server.listen(41730, "127.0.0.1", ready));
const browser = await chromium.launch({ headless: true });
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, locale: "en-US" });
  await page.route(/^https?:\/\/(?!127\.0\.0\.1)/, (route) => route.abort());
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  await page.locator("input[type=password]").first().waitFor({ timeout: 30000 });
  if (capture) await page.screenshot({ path: join(root, "signin.png") });
} finally {
  await browser.close();
  server.close();
}
