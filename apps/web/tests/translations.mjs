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
        assert.equal(
          await panel
            .locator(".translation-fields")
            .first()
            .locator("input[type=password]")
            .count(),
          0,
        );
        await panel.getByRole("button", { name: "Save", exact: true }).click();
        await page.keyboard.press("Escape");
        assert.equal(calls, 0);
        await translate(one.id);
        await row(one.id)
          .getByText("Hello **Sam** !", { exact: true })
          .waitFor();
        assert.equal(
          await row(one.id)
            .getByText(/Always translate here/)
            .count(),
          0,
        );
        await row(one.id)
          .getByRole("button", { name: "Translation", exact: true })
          .click();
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
      const actions = [];
      await page.route("https://actions.example.test/**", async (route) => {
        const req = route.request();
        const body = req.postDataJSON();
        assert.equal(req.headers().cookie, undefined);
        actions.push(body);
        await route.fulfill({
          json: body.messages
            ? { choices: [{ message: { content: "AI result" } }] }
            : { text: "Checked " + body.text },
        });
      });
      const add = panel.getByRole("button", {
        name: "Add action",
        exact: true,
      });
      await panel.getByLabel("Action name").fill("Lookup");
      await panel
        .getByLabel("HTTPS URL", { exact: true })
        .fill("https://actions.example.test/check");
      await panel.getByLabel("Instruction", { exact: true }).fill("ticket");
      await add.click();
      await panel.getByText("Delete · Lookup").waitFor();
      await panel.getByRole("switch", { name: "Prompt", exact: false }).click();
      await panel.getByLabel("Action name").fill("Explain");
      await panel
        .getByLabel("HTTPS base URL")
        .fill("https://actions.example.test/v1");
      await panel.getByLabel("Model", { exact: true }).fill("small");
      await panel
        .getByLabel("Instruction", { exact: true })
        .fill("Explain this");
      await add.click();
      await panel.getByText("Delete · Explain").waitFor();
      await page.keyboard.press("Escape");
      const run = async (name) => {
        await row(one.id).locator(".row-more").click();
        await page.getByRole("button", { name, exact: true }).click();
      };
      assert.equal(actions.length, 0);
      await run("Lookup");
      await row(one.id)
        .getByText("Checked Bonjour **Sam** !", { exact: true })
        .waitFor();
      await run("Explain");
      await row(one.id).getByText("AI result", { exact: true }).waitFor();
      assert.deepEqual(actions, [
        { text: "Bonjour **Sam** !", instruction: "ticket" },
        {
          model: "small",
          messages: [
            { role: "system", content: "Explain this" },
            { role: "user", content: "Bonjour **Sam** !" },
          ],
        },
      ]);
      await row(one.id).getByText("Always run here").first().click();
      await page.getByLabel("Text contains (optional)").fill("ENCORE");
      await page.getByRole("button", { name: "Enable", exact: true }).click();
      await row(two.id)
        .getByText("Checked Bonjour encore", { exact: true })
        .waitFor();
      assert.equal(actions.length, 3);
      console.log(
        "Custom HTTP and prompt actions, private results, room filter and independent outputs passed",
      );
      await row(two.id).getByText("Stop automatic action").click();
      await row(one.id).getByText("Hide", { exact: true }).first().click();
      await row(one.id).getByText("Hide", { exact: true }).first().click();
      await translate(one.id);
      await choice.selectOption("libre");
      await panel
        .getByLabel("HTTPS base URL")
        .fill("https://translations.example.test");
      await panel.getByRole("button", { name: "Save", exact: true }).click();
      await panel.getByText("Saved", { exact: true }).first().waitFor();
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
      await result
        .getByRole("button", { name: "Translation", exact: true })
        .click();
      await result.getByText(/Always translate here/).click();
      await page.keyboard.press("Escape");
      assert.equal(requests.length, 1);
      await result.getByText(/Always translate here/).click();
      await page.getByRole("button", { name: "Enable", exact: true }).click();
      await row(two.id).getByText("Hello encore", { exact: true }).waitFor();
      const editor = page.locator(".rich-composer:visible").first();
      await editor.fill("Good morning");
      const draftButton = page.getByRole("button", {
        name: "Translate before sending",
      });
      await draftButton.click();
      const review = page.locator("dialog:has(.draft-translation)");
      await review.waitFor();
      assert.equal(await review.locator("input").inputValue(), "fr");
      await page.keyboard.press("Escape");
      assert.equal(await editor.innerText(), "Good morning");
      const passes = [];
      await page.route(
        "https://translations.example.test/**",
        async (route) => {
          const { q, target } = route.request().postDataJSON();
          passes.push([q, target]);
          await route.fulfill({
            json:
              target === "fr"
                ? {
                    translatedText: "Bonjour",
                    detectedLanguage: { language: "en" },
                  }
                : {
                    translatedText: "Hello",
                    detectedLanguage: { language: "fr" },
                  },
          });
        },
      );
      await draftButton.click();
      await review
        .getByRole("button", { name: "Translate", exact: true })
        .click();
      await review.getByText("Hello", { exact: true }).waitFor();
      assert.equal(await editor.innerText(), "Good morning");
      assert.deepEqual(passes, [
        ["Good morning", "fr"],
        ["Bonjour", "en"],
      ]);
      await review.getByText("Use translation", { exact: true }).click();
      assert.equal(await editor.innerText(), "Bonjour");
      assert.equal(
        await page
          .locator(".message-row")
          .getByText("Bonjour", { exact: true })
          .count(),
        0,
      );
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
