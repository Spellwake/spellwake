import { chromium } from "@playwright/test";
import assert from "node:assert/strict";

// Exercise the portable build without a server or external requests.
const url = new URL("./dist/Spellwake.html", import.meta.url).href;
const browser = await chromium.launch({ channel: "chromium", args: ["--mute-audio"] });
try {
  for (const [width, height, mode] of [
    [1366, 768, "desktop"],
    [390, 844, "phone"],
    [820, 1024, "reduce"],
    [740, 360, "fallback"],
  ]) {
    const mobile = mode === "phone";
    const page = await browser.newPage({
      viewport: { width, height },
      isMobile: mobile,
      hasTouch: mobile,
      reducedMotion: mode === "reduce" ? "reduce" : "no-preference",
      offline: true,
    });
    page.setDefaultTimeout(12000);
    const errors = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") errors.push(m.text().slice(0, 140));
    });
    if (mode === "fallback")
      await page.addInitScript(() => {
        const get = HTMLCanvasElement.prototype.getContext;
        HTMLCanvasElement.prototype.getContext = function (key, ...args) {
          return key === "webgl2" ? null : get.call(this, key, ...args);
        };
      });
    await page.goto(url);
    const press = async (selector) => (mobile ? page.tap(selector) : page.click(selector));
    if (mode === "desktop" || mobile) {
      await page.waitForFunction(() => document.querySelector("#weave").width > 300);
      assert.equal(await page.isVisible(".interface"),false);
      await page.keyboard.press("Escape");
    }
    await page.waitForFunction(() => document.querySelector("#film").style.opacity === "1");
    const playing = () => page.evaluate(() => !document.querySelector("#film").paused);
    if (mode === "reduce") {
      assert.equal(await playing(), false);
      await press("#pause");
    }
    await page.waitForFunction(() => document.querySelector("#film").currentTime > 0);
    await press("#pause");
    assert.equal(await playing(), false);
    await press("#pause");
    await page.evaluate(() =>
      window.scrollTo(0, (document.documentElement.scrollHeight - innerHeight) * 0.09),
    );
    await page.waitForFunction(() => document.querySelector("#film").paused);
    if (mode === "desktop" || mobile) assert.equal(await page.isVisible("#weave"), true);
    await press("#menu");
    await page.keyboard.press("Escape");
    assert.equal(await page.isVisible("dialog"), false);
    assert.equal(await page.evaluate(() => document.activeElement.id), "menu");
    for (const [i, name] of ["collect", "build", "compete", "end"].entries()) {
      await press("#menu");
      await press(`dialog [data-jump="${i + 1}"]`);
      await page.waitForFunction(
        (selector) => document.querySelector(selector).style.opacity === "1",
        "." + name,
      );
      const inside = await page.evaluate((s) => {
        const el = document.querySelector(s),
          r = el.getBoundingClientRect();
        return [
          r.x >= -1,
          r.right <= innerWidth + 1,
          r.top >= 0,
          r.bottom <= innerHeight + 1,
          document.documentElement.scrollWidth <= innerWidth,
        ];
      }, "." + name);
      assert.ok(inside.every(Boolean), mode + " " + name + " bounds " + inside);
    }
    await press(".again");
    if (mode === "desktop" || mobile) {
      await page.waitForFunction(() => document.querySelector("#advance span").textContent === "Skip intro");
      await page.keyboard.press("Escape");
    }
    await page.waitForFunction(() => !document.querySelector("#film").paused);
    assert.ok(
      await page.evaluate(() => Array.from(document.images).every((image) => image.naturalWidth > 0)),
    );
    assert.deepEqual(errors, []);
    console.log(mode, width, height, "passed");
    await page.close();
  }
} finally {
  await browser.close();
}
