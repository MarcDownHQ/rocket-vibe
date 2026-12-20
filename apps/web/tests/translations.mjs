import assert from "node:assert/strict";
import { chromium } from "playwright";
const base = process.env.RV_WEB_TEST_URL || "http://127.0.0.1:3417";
assert.ok(["127.0.0.1", "localhost"].includes(new URL(base).hostname));
const username = process.env.RV_WEB_REMINDERS_USER || "webreminders";
const password = process.env.RV_WEB_TEST_PASSWORD;
assert.ok(password, "Set RV_WEB_TEST_PASSWORD for the disposable test account");
const call = async (path, token, body) => {
  const response = await fetch(base + path, {
    method: body === undefined ? "GET" : "POST",
    headers: {
      ...(token ? { Authorization: "Bearer " + token } : {}),
      ...(body !== undefined ? { "Content-Type": "application/json" } : {}),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const value = response.status === 204 ? undefined : await response.json();
  assert.ok(
    response.ok,
    path + " " + response.status + " " + JSON.stringify(value),
  );
  return value;
};
const me = await call("/api/v1/auth/login", null, { username, password });
const room = await call("/api/v1/rooms", me.token, {
  name: "translation-" + crypto.randomUUID().slice(0, 8),
  private: false,
  operation_id: crypto.randomUUID(),
});
const send = (text) =>
  call("/api/v1/rooms/" + room.id + "/messages", me.token, {
    operation_id: crypto.randomUUID(),
    text,
  });

const one = await send("Bonjour **Sam** !");
const two = await send("Bonjour encore");
const browser = await chromium.launch({ headless: true });
try {
  for (const unlocked of [false, true]) {
    const page = await browser.newPage({
      locale: "en-US",
      serviceWorkers: "block",
    });
    page.setDefaultTimeout(16000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    const requests = [];
    await page.route("https://translations.example.test/**", async (route) => {
      const req = route.request();
      requests.push({
        url: req.url(),
        headers: req.headers(),
        payload: req.postDataJSON(),
      });
      const { q } = req.postDataJSON();
      await route.fulfill({
        json: {
          translatedText: q.replace("Bonjour", "Hello"),
          detectedLanguage: { language: "fr" },
        },
      });
    });
    try {
      await page.goto(base);
      const icon = page.locator(".unicorn-hero");
      const lock = page.getByText("Hide experimental integrations");
      await icon.waitFor();
      assert.equal(await lock.count(), 0);
      if (unlocked) {
        await icon.evaluate((node) => {
          for (let i = 0; i < 8; i++) node.click();
        });
        assert.equal(await lock.count(), 0);
        await icon.click();
        await lock.click();
        assert.equal(await lock.count(), 0);
        await icon.evaluate((node) => {
          for (let i = 0; i < 9; i++) node.click();
        });
        await lock.waitFor();
        await page.reload();
        await lock.waitFor();
      }
      await page.getByLabel("Username or email").fill(username);
      await page.getByLabel("Password", { exact: true }).fill(password);
      await page.getByRole("button", { name: "Sign in", exact: true }).click();
      await page.locator(".status-dot").waitFor();
      await page
        .locator('[data-room="' + room.id + '"]')
        .first()
        .click();
      const row = (id) => page.locator('[data-id="' + id + '"]');
      const translate = async (id) => {
        await row(id).locator(".row-more").click();
        await page
          .getByRole("button", { name: "Translate", exact: true })
          .click();
      };
      await translate(one.id);
      const panel = page.locator("dialog.settings-dialog");
      const choice = panel.getByLabel("Translation", { exact: true });
      await choice.waitFor();
      assert.equal(
        await choice.locator('option[value="experimental"]').count(),
        unlocked ? 1 : 0,
      );
      if (unlocked) {
        let calls = 0;
        await page.route(
          "https://translate.googleapis.com/**",
          async (route) => {
            const req = route.request();
            calls++;
            assert.equal(req.method(), "POST");
            assert.equal(req.headers().cookie, undefined);
            assert.equal(req.headers().authorization, undefined);
            assert.equal(
              new URLSearchParams(req.postData()).get("q"),
              calls === 1 ? "Bonjour [RVX1]Sam[RVX2] !" : "Bonjour encore",
            );
            await route.fulfill({
              json: {
                sentences: [
                  { trans: "Hello " },
                  { trans: calls === 1 ? "[RVX1]Sam[RVX2] !" : "encore" },
                ],
                src: "fr",
              },
            });
          },
        );
        await choice.selectOption("experimental");
        await panel.getByText(/unofficial interface/).waitFor();
        assert.equal(await panel.locator("input[type=password]").count(), 0);
        await panel.getByRole("button", { name: "Save", exact: true }).click();
        await page.keyboard.press("Escape");
        assert.equal(calls, 0);
        await translate(one.id);
        await row(one.id)
          .getByText("Hello **Sam** !", { exact: true })
          .waitFor();
        await row(one.id)
          .getByText(/Always translate here/)
          .click();
        assert.equal(calls, 1);
        await page.getByRole("button", { name: "Enable", exact: true }).click();
        await row(two.id).getByText("Hello encore", { exact: true }).waitFor();
        assert.equal(calls, 2);
        await row(one.id).getByText("Stop auto-translation").click();
        assert.deepEqual(errors, []);
        console.log(
          "Experimental unlock, relock, keyless room translation passed",
        );
        continue;
      }
      await choice.selectOption("libre");
      await panel
        .getByLabel("HTTPS base URL")
        .fill("https://translations.example.test");
      await panel.getByRole("button", { name: "Save", exact: true }).click();
      await panel.getByText("Saved", { exact: true }).waitFor();
      await page.keyboard.press("Escape");
      assert.equal(requests.length, 0);
      await translate(one.id);
      const result = row(one.id).locator(".translation-result");
      await result.getByText("Hello **Sam** !", { exact: true }).waitFor();
      assert.equal(requests.length, 1);
      assert.equal(requests[0].headers.authorization, undefined);
      assert.equal(requests[0].headers.cookie, undefined);
      assert.deepEqual(requests[0].payload, {
        q: "Bonjour [RVX1]Sam[RVX2] !",
        source: "auto",
        target: "en",
        format: "text",
      });
      await result.getByText(/Always translate here/).click();
      await page.keyboard.press("Escape");
      assert.equal(requests.length, 1);
      await result.getByText(/Always translate here/).click();
      await page.getByRole("button", { name: "Enable", exact: true }).click();
      await row(two.id).getByText("Hello encore", { exact: true }).waitFor();
      await result.getByText("Stop auto-translation").click();
      await result.getByText("Hide", { exact: true }).click();
      assert.equal(await result.innerText(), "");
      assert.deepEqual(errors, []);
      console.log(
        "Inline translation, consent, request privacy, room rule and hide passed",
      );
    } catch (error) {
      console.error(
        errors,
        await page
          .locator("body")
          .innerText()
          .then((s) => s.slice(-750)),
      );
      throw error;
    } finally {
      await page.close();
    }
  }
} finally {
  await browser.close();
}
