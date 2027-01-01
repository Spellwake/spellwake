/* global URL, console, process */
/* global DOMMatrix, HTMLCanvasElement, HTMLImageElement, Image, MutationObserver, WebGL2RenderingContext, document,
          getComputedStyle, innerHeight, innerWidth, scrollY, window */
import { chromium } from "@playwright/test";
import assert from "node:assert/strict";

// Exercise the portable build without a server or external requests.
const url = new URL("./review/Spellwake.html", import.meta.url).href;
const agreementUrl =
  process.env.SPELLWAKE_RELEASE_ASSETS === "true"
    ? "https://app.spellwake.com/agreement"
    : "http://127.0.0.1:6204/agreement";
const crucibleUrl =
  process.env.SPELLWAKE_RELEASE_ASSETS === "true"
    ? "https://app.spellwake.com/crucible"
    : "http://127.0.0.1:6204/crucible";

async function checkSoundPreference(allowed) {
  const policy = allowed ? "no-user-gesture-required" : "document-user-activation-required";
  const browser = await chromium.launch({
    channel: "chromium",
    args: ["--mute-audio", "--autoplay-policy=" + policy],
  });
  try {
    const page = await browser.newPage({ reducedMotion: "reduce", offline: true });
    page.setDefaultTimeout(6000);
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    const theme = page.locator("#theme");
    const checkSound = async (on) => {
      await page.waitForSelector(`#sound[aria-pressed="${on}"]`);
      assert.equal(
        await page.locator("#sound").getAttribute("title"),
        on ? "Turn sound off" : "Turn sound on",
      );
      await page.waitForFunction((on) => {
        const audio = document.querySelector("#theme");
        return on ? !audio.paused && audio.currentTime > 0 : audio.paused;
      }, on);
    };
    // Test reloads on the shipped page without reparsing the portable copy's embedded media.
    await page.goto(new URL("./dist/index.html", import.meta.url).href);
    await checkSound(false);
    assert.equal(await theme.getAttribute("src"), null);
    await page.click("#sound");
    await checkSound(true);
    assert.equal(await theme.getAttribute("src"), "media/music-the-sleeping-kingdom.mp3");
    assert.equal(await theme.evaluate((audio) => audio.loop), true);
    await page.click("#menu");
    await page.waitForFunction(() => document.querySelector("#theme").paused);
    const position = await theme.evaluate((audio) => audio.currentTime);
    await page.keyboard.press("Escape");
    await checkSound(true);
    assert.ok(await theme.evaluate((audio) => audio.currentTime) >= position);
    await page.reload();
    await checkSound(allowed);
    if (!allowed) {
      await page.click("#sound");
      await checkSound(true);
    }
    await page.click("#sound");
    await page.reload();
    await checkSound(false);
    assert.equal(await theme.getAttribute("src"), null);
    assert.deepEqual(errors, []);
    console.log("Sound preference passed", policy);
  } finally {
    await browser.close();
  }
}

// Playback can advance even when the compositor only shows the blurred backdrop.
// Sample the displayed picture inside the letterbox, away from the controls.
async function checkPicture(page, width, height) {
  const frame = await page.screenshot({
    clip: {
      x: Math.floor(0.1 * width),
      y: Math.floor(0.45 * height),
      width: Math.floor(0.8 * width),
      height: Math.floor(0.1 * height),
    },
  });
  const detail = await page.evaluate(async (png) => {
    const image = new Image();
    image.src = "data:image/png;base64," + png;
    await image.decode();
    const canvas = document.createElement("canvas");
    canvas.width = image.width;
    canvas.height = image.height;
    const ctx = canvas.getContext("2d");
    ctx.drawImage(image, 0, 0);
    const { data } = ctx.getImageData(0, 0, image.width, image.height);
    let edges = 0;
    for (let y = 0; y < image.height; y++) {
      for (let x = 1; x < image.width; x++) {
        const i = (y * image.width + x) * 4;
        if (Math.abs(data[i + 1] - data[i - 3]) > 14) edges++;
      }
    }
    return edges / (image.width * image.height);
  }, frame.toString("base64"));
  assert.ok(detail > 0.001, `Missing gameplay detail at ${width}×${height} (${detail})`);
}

async function checkResponsiveArt(browser) {
  const page = await browser.newPage({
    viewport: { width: 1440, height: 900 },
    reducedMotion: "reduce",
    offline: true,
  });
  const requests = [];
  page.on("request", (request) => {
    if (request.url().includes("/media/backgrounds-")) requests.push(request.url());
  });
  await page.goto(new URL("./dist/index.html", import.meta.url).href);
  const headings = await page.locator(".copy h2").allTextContents();
  const [openPlay, collectionPlay] = await page.locator(".free p").allTextContents();
  const tagline = await page.locator(".tagline").textContent();
  const description = `${headings.join(" ")} ${openPlay} ${collectionPlay}`;
  for (const selector of ['name="description"', 'property="og:description"', 'name="twitter:description"']) {
    assert.equal(await page.locator(`meta[${selector}]`).getAttribute("content"), description);
  }
  const title = "Spellwake – An unofficial digital tabletop for MTG";
  assert.equal(await page.title(), title);
  for (const selector of ['property="og:title"', 'name="twitter:title"']) {
    assert.equal(await page.locator(`meta[${selector}]`).getAttribute("content"), title);
  }
  for (const selector of ['property="og:image:alt"', 'name="twitter:image:alt"']) {
    assert.equal(await page.locator(`meta[${selector}]`).getAttribute("content"), `Spellwake – ${tagline}`);
  }
  const structured = JSON.parse(await page.locator('script[type="application/ld+json"]').textContent());
  const appNode = structured["@graph"].find((entry) => entry["@type"] === "SoftwareApplication");
  assert.equal(appNode.description, description);
  assert.equal(appNode.url, "https://spellwake.com/");
  assert.equal(appNode.image, appNode.url + "og-image.png");
  assert.equal(appNode.offers.price, "0");
  assert.equal(appNode.about.name, "Magic: The Gathering");
  for (const selector of ['property="og:image"', 'name="twitter:image"']) {
    assert.equal(await page.locator(`meta[${selector}]`).getAttribute("content"), appNode.image);
  }
  const size = await page.evaluate(async () => {
    const preview = new Image();
    preview.src = "./og-image.png";
    await preview.decode();
    return [preview.naturalWidth, preview.naturalHeight];
  });
  assert.deepEqual(size, [1200, 630]);
  const images = page.locator(".land img[sizes]");
  const count = await images.count();
  if (process.env.SPELLWAKE_RELEASE_ASSETS === "true") assert.equal(count, 3);
  // Local previews can omit artwork.
  if (count === 3) {
    for (const [i, artist] of ["Johannes Voss", "Seb McKinnon", "Chippy"].entries()) {
      // The opening queues the next painting without any scroll input.
      const image = images.nth(i);
      await page.waitForFunction(
        (index) => document.querySelectorAll(".land img")[index].naturalWidth > 0,
        i,
      );
      assert.equal(await image.getAttribute("data-artist"), artist);
      const widths = await image.evaluate((el) => el.srcset.split(", ").map((src) => src.split(" ")[1]));
      if (process.env.SPELLWAKE_RELEASE_ASSETS === "true") {
        assert.deepEqual(widths, ["1024w", "1536w", "2048w", "3200w", "4096w"]);
      }
      assert.ok(requests.includes(await image.evaluate((el) => el.currentSrc)));
    }
    assert.equal(requests.length, 3);
    console.log("Responsive artwork preloading passed");
  }
  await page.close();
}

async function checkEarlyDownloads(browser) {
  const installers = JSON.parse(process.env.SITE_INSTALLERS || "{}");
  for (const [userAgent, architecture, device, expected] of [
    ["Macintosh; Intel Mac OS X", "arm", "mac", "macArm64"],
    ["Macintosh; Intel Mac OS X", "x86", "mac", "macX64"],
    ["Macintosh; Intel Mac OS X", null, "mac", "macArm64"],
    ["Linux; Ubuntu; x86_64", null, "linux", "deb"],
    ["Linux; x86_64", null, "linux", "appImage"],
  ]) {
    const page = await browser.newPage({ userAgent, offline: true });
    await page.addInitScript((architecture) => {
      // After skipping, the chooser must work even if the opening frame is still loading.
      HTMLImageElement.prototype.decode = () => new Promise(() => {});
      Object.defineProperty(window.navigator, "userAgentData", {
        value: architecture ? { getHighEntropyValues: async () => ({ architecture }) } : undefined,
      });
    }, architecture);
    await page.goto(new URL("./dist/index.html", import.meta.url).href, {
      waitUntil: "domcontentloaded",
    });
    assert.equal(await page.isVisible("#download-jump"), false);
    await page.keyboard.press("Escape");
    await page.click("#download-jump");
    await page.waitForSelector("#downloads[open]");
    assert.equal(await page.evaluate(() => document.activeElement.id), "device-" + device);
    assert.ok(await page.isVisible("#download"));
    const panel = page.locator("#install-" + device);
    const first = panel.locator(".installer:first-child a");
    if (installers[expected]) {
      assert.equal(await first.getAttribute("href"), installers[expected]);
      assert.equal(await panel.locator(".recommended").count(), device === "mac" && !architecture ? 0 : 1);
      assert.equal(await panel.locator(".install-tip, .chip-help").count(), 0);
      if (device === "mac") {
        for (const colorScheme of ["dark", "light"]) {
          await page.emulateMedia({ colorScheme });
          for (const key of ["macArm64", "macX64"]) {
            if (!installers[key]) continue;
            const href = (colorScheme === "dark" && installers[key + "Dark"]) || installers[key];
            await page.waitForFunction(
              ({ key, href }) => document.querySelector(`[data-package="${key}"] a`)?.href === href,
              { key, href },
            );
          }
        }
      }
    } else if (device === "mac" && architecture) {
      assert.equal(await first.count(), 0, "Do not recommend an incompatible chip");
    }
    await page.close();
  }
  console.log("Download shortcuts after skipping the opening passed");
}

async function checkScryfallArt(browser) {
  const page = await browser.newPage({ reducedMotion: "reduce", offline: true });
  const requests = [];
  await page.route(/^https?:/, (route) => {
    requests.push(route.request().url());
    return route.abort();
  });
  for (const offline of [true, false]) {
    await page.context().setOffline(offline);
    await page.goto(url);
    const portraits = page.locator("#ranks .portrait");
    const sources = await portraits.evaluateAll((images) => images.map((img) => img.dataset.crop));
    const faces = page.locator("#fan .card img");
    const scans = await faces.evaluateAll((images) => images.map((img) => img.dataset.face));
    const labels = await page
      .locator("#fan .card")
      .evaluateAll((buttons) => buttons.map((button) => button.getAttribute("aria-label")));
    assert.equal(new Set(scans).size, 7);
    assert.ok(scans[2].includes("c4d1835a-913f-4979-953b-ddd933214538"));
    assert.ok(labels.every((label) => label.endsWith("Obsidian Charcoal Matte sleeve")));
    assert.match(labels.at(-1), /^Brainstorm, original frame foil, Near Mint card,/);
    assert.match(labels.at(-2), /^Bitterblossom, nonfoil, Lightly Played card,/);
    assert.match(labels.at(-3), /^Force of Will, traditional foil, Near Mint card,/);
    assert.equal(labels.filter((label) => label.includes(", nonfoil,")).length, 5);
    assert.match(labels.at(1), /^Wasteland, nonfoil, Unplayable card,/);
    assert.match(labels.at(2), /^Llanowar Elves, nonfoil, Moderately Played card,/);
    assert.equal(
      await page.locator("#ranks canvas").getAttribute("aria-label"),
      "Bronze IV, Diamond I, Gold II",
    );
    assert.equal(await portraits.nth(1).getAttribute("alt"), "Diamond I · Jace, the Mind Sculptor");
    assert.deepEqual(
      await page
        .locator(".portrait-credits a")
        .evaluateAll((links) => links.map((link) => [link.textContent, link.href, link.target])),
      [
        ["Lucas Graciano", "https://www.lucasgraciano.com/", "_blank"],
        ["Jason Chan", "https://www.jasonchanart.com/", "_blank"],
        ["Rebecca Guay", "https://www.rebeccaguay.com/", "_blank"],
      ],
    );
    for (const src of scans) assert.match(src, /^https:\/\/cards\.scryfall\.io\/normal\/front\//);
    assert.equal(sources.length, 3);
    for (const src of sources) assert.match(src, /^https:\/\/cards\.scryfall\.io\/art_crop\//);
    assert.ok(
      await portraits.evaluateAll((images) =>
        images.every((img) => img.dataset.model.startsWith("data:model/gltf-binary;base64,")),
      ),
    );
    // Requests should start during the opening, even if no chapter is visited.
    if (!offline)
      await page.waitForFunction(() =>
        Array.from(document.querySelectorAll(".card img, #ranks .portrait")).every(
          (img) => img.src && img.complete,
        ),
      );
    assert.deepEqual(requests.sort(), offline ? [] : [...sources, ...scans].sort());
    // The seals enter before their attribution becomes interactive.
    await page.evaluate(() =>
      window.scrollTo(0, (document.documentElement.scrollHeight - innerHeight) * (2.8 / 4)),
    );
    await page.waitForSelector("#ranks:not([inert]) canvas");
    assert.ok(await page.locator(".portrait-credits").evaluate((credits) => credits.inert));
    await page.locator('.progress [data-jump="3"]').evaluate((button) => button.click());
    await page.waitForSelector(".portrait-credits:not([inert])", { state: "attached" });
    await page.waitForFunction(
      () => {
        const canvas = document.querySelector("#ranks canvas");
        const ctx = canvas.getContext("2d");
        // The empty apertures are still enclosed by three real metal seals.
        return (
          canvas.width > 300 &&
          [0.21, 0.5, 0.79].every(
            (x) => ctx.getImageData(canvas.width * x, canvas.height * 0.57, 1, 1).data[3] > 0,
          )
        );
      },
      null,
      { timeout: 12000 },
    );
    assert.equal(await page.locator("#ranks img:visible").count(), 0);
    assert.equal(await page.isVisible(".portrait-credits"), false);
    for (const chapter of [1, 2]) {
      await page.locator(`.progress [data-jump="${chapter}"]`).evaluate((button) => button.click());
      assert.equal(await page.locator("#fan .card:visible").count(), 0);
      assert.equal(await page.locator("#fan img[src]:not([src^='https://cards.scryfall.io/'])").count(), 0);
      assert.ok(
        await page.locator("#fan canvas").evaluate((canvas) => {
          const ctx = canvas.getContext("2d");
          return !ctx.getImageData(0, 0, canvas.width, canvas.height).data.some((value) => value);
        }),
      );
    }
    assert.deepEqual(requests.sort(), offline ? [] : [...sources, ...scans].sort());
  }
  await page.close();
  console.log("Hand and rank portraits passed offline and after failed requests");
}

const browser = await chromium.launch({ channel: "chromium", args: ["--mute-audio"] });
try {
  await checkEarlyDownloads(browser);
  await checkResponsiveArt(browser);
  await checkScryfallArt(browser);
  for (const [width, height, mode, platform, userAgent] of [
    [1366, 768, "desktop", "Windows", "Mozilla/5.0 (Windows NT 10.0; Win64; x64)"],
    [390, 844, "phone", "iPhone", "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X)"],
    [820, 1024, "reduce", "Mac", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)"],
    [740, 360, "fallback", "Android", "Mozilla/5.0 (Linux; Android 15)"],
  ]) {
    const mobile = mode === "phone";
    const useGL = mode === "desktop" || mobile;
    const page = await browser.newPage({
      viewport: { width, height },
      userAgent,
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
    if (useGL)
      await page.addInitScript(() => {
        const fullscreen = WebGL2RenderingContext.prototype.drawArrays;
        window.videoFrames = 0;
        WebGL2RenderingContext.prototype.drawArrays = function (...args) {
          if (this.canvas.dataset.mode === "playback") window.videoFrames++;
          fullscreen.apply(this, args);
          const probe = window.markProbe;
          if (!probe || this.getParameter(this.FRAMEBUFFER_BINDING)) return;
          if (probe.opening) {
            // Sample the formed mark before the automatic launch can inflate its radius.
            const program = this.getParameter(this.CURRENT_PROGRAM);
            probe.time = this.getUniform(program, this.getUniformLocation(program, "time"));
            if (probe.time < 3.7 || probe.time > 4.85) return;
          }
          // Measure how far the gold strands spread from the center, in logo heights.
          const w = this.drawingBufferWidth;
          const h = this.drawingBufferHeight;
          const size = probe.opening ? Math.min(h * 0.61, w * 0.91) : Math.min(h * 0.315, w * 0.465);
          const half = Math.floor(size * 0.7);
          const n = 2 * half;
          const pixels = new Uint8Array(n * n * 4);
          const cy = h * (probe.opening ? 0.508 : w > h ? 0.73 : 0.72);
          this.readPixels(w / 2 - half, cy - half, n, n, this.RGBA, this.UNSIGNED_BYTE, pixels);
          let total = 0;
          let radius = 0;
          for (let y = 0; y < n; y += 4) {
            for (let x = 0; x < n; x += 4) {
              const light = Math.max(0, pixels[(y * n + x) * 4] - 65);
              total += light;
              radius += light * Math.hypot(x - half, y - half);
            }
          }
          if (total) {
            probe.frames++;
            probe.current = radius / (total * size);
            probe.peak = Math.max(probe.peak, probe.current);
          }
        };
        // Count vertices submitted during the opening, a local burn and the first scroll.
        const draw = WebGL2RenderingContext.prototype.drawArraysInstanced;
        window.passes = { threads: 0, opening: 0, scroll: 0 };
        WebGL2RenderingContext.prototype.drawArraysInstanced = function (mode, first, vertices, count) {
          if (mode === this.LINE_STRIP) window.passes.threads = count;
          if (mode === this.POINTS) {
            const playing = document.querySelector("#skip").hidden;
            const phase = scrollY > 0 ? "scroll" : playing ? "click" : "opening";
            window.passes[phase] = vertices * count;
            // Inspect the moving frame before the rising embers are drawn.
            if (window.probe?.phase === phase) {
              const pixel = new Uint8Array(4);
              const alpha = (x, y = 0.43) => {
                this.readPixels(
                  x * this.drawingBufferWidth,
                  (1 - y) * this.drawingBufferHeight,
                  1,
                  1,
                  this.RGBA,
                  this.UNSIGNED_BYTE,
                  pixel,
                );
                return pixel[3];
              };
              const { expected } = window.probe;
              if (expected.every(([x, a, y]) => alpha(x, y) === a)) window.probe = null;
            }
          }
          return draw.call(this, mode, first, vertices, count);
        };
      });
    await page.goto(url);
    const probe = (expected, phase = "click") =>
      page.evaluate(
        (request) => {
          window.probe = request;
        },
        { expected, phase },
      );
    const checkFrame = () => page.waitForFunction(() => window.probe === null);
    const press = async (selector) => (mobile ? page.tap(selector) : page.click(selector));
    const checkPlayback = async () => {
      await page.waitForSelector('#weave[data-mode="playback"]', { timeout: 35000 });
      const start = await page.evaluate(() => window.videoFrames);
      await page.waitForFunction((start) => window.videoFrames >= start + 3, start);
      await checkPicture(page, width, height);
    };
    if (useGL) {
      await page.waitForFunction(() => document.querySelector("#weave").width > 300);
      assert.equal(await page.isVisible(".interface"), false);
      assert.equal(await page.locator("#skip").evaluate((el) => getComputedStyle(el).opacity), "0");
      if (mobile) await page.keyboard.press("Escape");
      else {
        await page.waitForFunction(() => window.passes.threads > 0);
        assert.equal(await page.isVisible(".interface"), false);
        const x = width / 2;
        const y = height * 0.492;
        await page.mouse.move(x, y);
        await page.evaluate(() => {
          window.markProbe = { opening: true, peak: 0, frames: 0 };
        });
        await page.waitForFunction(() => window.markProbe.frames > 0, null, { timeout: 35000 });
        const resting = await page.evaluate(() => window.markProbe.current);
        for (let i = 0; i < 3; i++) await page.mouse.click(x, y);
        await page.mouse.down();
        await page.waitForFunction(() => window.markProbe.time > 4.85);
        const peak = await page.evaluate(() => {
          const peak = window.markProbe.peak;
          window.markProbe = null;
          return peak;
        });
        assert.ok(peak > resting + 0.06, "Opening burst radii " + [resting, peak]);
      }
    }
    if (useGL) await checkPlayback();
    else await page.waitForFunction(() => document.querySelector("#film").style.opacity === "1");
    if (mode === "desktop") {
      // A hold through the launch must not ignite the movie.
      await page.mouse.move(width / 2 + 20, height / 2);
      await page.mouse.up();
      assert.equal(await page.locator("#weave").getAttribute("data-mode"), "playback");
    }
    assert.ok(await page.isVisible(".interface"));
    // Native playback can show its first frame before the header shortcut fades in.
    await page.locator("#download-jump").waitFor({ state: "visible" });
    await page.evaluate(() => document.fonts.ready);
    const gaps = await page.evaluate(() => {
      const header = document.querySelector("header").getBoundingClientRect();
      const footer = document.querySelector("footer").getBoundingClientRect();
      return [header.top, innerWidth - header.right, innerHeight - footer.bottom, footer.left];
    });
    assert.ok(Math.max(...gaps) - Math.min(...gaps) < 0.1, mode + " edge spacing " + gaps);
    const header = await page.locator("header").evaluate((el) => {
      const mark = el.querySelector(".brand img");
      const button = getComputedStyle(el.querySelector("#download-jump"));
      return {
        text: el.innerText.trim(),
        logo: mark.src === document.querySelector("#static-mark").src,
        filter: getComputedStyle(mark).filter,
        buttonFont: button.fontFamily.split(",")[0].replaceAll('"', ""),
        buttonColor: button.backgroundColor,
        fonts: Array.from(document.fonts)
          .filter((f) => f.status === "loaded")
          .map((f) => f.family.replaceAll('"', ""))
          .sort(),
      };
    });
    assert.equal(header.text, "Download");
    assert.ok(header.logo && header.filter.includes("invert(1)"));
    assert.equal(header.buttonFont, "Plus Jakarta Sans");
    assert.equal(header.buttonColor, "rgb(239, 233, 216)");
    assert.deepEqual(header.fonts, ["Lora", "Plus Jakarta Sans"]);
    assert.equal(await page.isVisible(".tagline"), false);
    assert.equal(await page.getByRole("button", { name: /replay/i }).count(), 0);
    assert.equal(await page.locator("#pause").count(), 0);
    assert.equal(await page.locator("#sound").innerText(), "");
    assert.equal(await page.locator("#sound svg:visible").count(), 1);
    const prompt = page.locator(".prompts span:not([aria-hidden=true])");
    const credit = page.locator(".credit[aria-hidden=false]");
    const artists = await page
      .locator(".land")
      .evaluateAll((layers) => layers.map((layer) => layer.querySelector("img")?.dataset.artist));
    assert.equal(artists.length, 3);
    assert.equal(await credit.count(), 0);
    const footerBox = await page.locator("#advance").boundingBox();
    assert.equal(await prompt.innerText(), "Scroll");
    await page.evaluate(() => {
      window.footerTransitions = new Set();
      document.querySelector("footer").addEventListener("transitionrun", (event) => {
        if (event.propertyName === "visibility" || event.pseudoElement) return;
        const control = event.target.closest(".credit")
          ? "credit"
          : event.target.closest(".prompts")
            ? "prompt"
            : event.target.closest("button")?.id;
        window.footerTransitions.add(`${control}:${event.propertyName}`);
      });
    });
    const checkBrandMotion = async (selector) => {
      const host = page.locator(selector);
      assert.ok(
        await host.evaluate((el) => {
          const image = el.querySelector("img");
          return (
            image.clientHeight === el.clientHeight && getComputedStyle(image).filter.includes("invert(1)")
          );
        }),
      );
      if (mode !== "desktop" && mode !== "reduce") return;
      await host.hover();
      const svg = host.locator("svg");
      if (mode === "desktop") {
        await svg.waitFor();
        const initial = await svg.evaluate((el) =>
          Array.from(el.querySelectorAll("path"), (path) => path.getAttribute("d")).join(),
        );
        await page.waitForFunction(
          ({ selector, initial }) =>
            Array.from(document.querySelectorAll(selector + " svg path"), (path) =>
              path.getAttribute("d"),
            ).join() !== initial,
          { selector, initial },
        );
      } else assert.equal(await svg.count(), 0);
      await page.mouse.move(width / 2, height / 4);
    };
    await checkBrandMotion(".brand");
    const playing = () => page.evaluate(() => !document.querySelector("#film").paused);
    if (mode === "reduce") {
      assert.equal(await playing(), false);
      await page.keyboard.press("Space");
    }
    await page.waitForFunction(() => document.querySelector("#film").currentTime > 0);
    if (useGL) {
      const stamp = await page.locator("#film").evaluate((el) => el.currentTime);
      if (mobile) await page.touchscreen.tap(width / 2, height / 4);
      else await page.mouse.move(width / 2, height / 2);
      await page.waitForFunction((t) => document.querySelector("#film").currentTime > t + 0.1, stamp);
      assert.ok(await page.isVisible('#weave[data-mode="playback"]'));
      if (mobile) await page.touchscreen.tap(width / 2, height / 2);
      else {
        await probe([
          [0.38, 0],
          [0.85, 255],
        ]);
        await page.mouse.click(width * 0.38, height * 0.43);
        await checkFrame();
      }
      await page.waitForSelector('#weave[data-mode="effect"]');
      const clickTime = await page.locator("#film").evaluate((el) => el.currentTime);
      await page.waitForFunction((t) => document.querySelector("#film").currentTime > t + 0.1, clickTime);
      assert.ok(await playing());
      await checkPlayback();
      if (!mobile) {
        // One sparse pointer jump should cut out the entire path. The first
        // card then recovers while the button stays down over the last card.
        const move = (x) => page.mouse.move(width * x, height * 0.43);
        await move(0.2);
        await page.mouse.down();
        await probe([
          [0.2, 0],
          [0.5, 255],
        ]);
        await checkFrame();
        await move(0.74);
        await probe([
          [0.2, 0],
          [0.48, 0],
          [0.74, 0],
          [0.94, 255],
        ]);
        await checkFrame();
        assert.equal(await page.locator("#film").evaluate((el) => el.style.opacity), "0");
        await probe([
          [0.2, 255],
          [0.48, 255],
          [0.74, 0],
        ]);
        await checkFrame();
        assert.ok(await playing());
        await page.mouse.up();
        await move(0.45);
        await checkPlayback();
      }
    }
    await page.keyboard.press("Space");
    assert.equal(await playing(), false);
    await page.keyboard.press("Space");
    assert.equal(await page.isVisible("#weave"), useGL);
    for (const enabled of [true, false]) {
      await press("#sound");
      await page.waitForSelector(
        `#sound[aria-pressed="${enabled}"] svg:${enabled ? "last" : "first"}-child`,
      );
      await page.waitForSelector(`#sound svg:${enabled ? "first" : "last"}-child`, { state: "hidden" });
      assert.equal(await page.locator("#sound svg:visible").count(), 1);
    }
    const scrollToChapter = (p) =>
      page.evaluate(
        (p) => window.scrollTo(0, ((document.documentElement.scrollHeight - innerHeight) * p) / 4),
        p,
      );
    if (useGL) {
      const checkBurn = async () => {
        // Sample the intact top and the fully burned lower part of the movie,
        // accounting for the letterbox on portrait screens.
        const halfSpan = mobile ? 0.087 : 0.3;
        await probe(
          [
            [0.5, 255, 0.5 - halfSpan],
            [0.5, 0, 0.5 + halfSpan],
          ],
          "scroll",
        );
        await scrollToChapter(0.36);
        await checkFrame();
        await page.waitForSelector("#world.revealing #weave", { state: "visible" });
        assert.ok(await playing());
        assert.equal(await page.locator("#film").evaluate((el) => el.style.opacity), "0");
      };
      await checkBurn();
      await scrollToChapter(1);
      await page.waitForFunction(() => document.querySelector("#film").paused);
      assert.equal(await page.isVisible("#weave"), false);
      assert.ok(await page.isVisible(".everyone"));
      await checkBurn();
      await scrollToChapter(0);
      await checkPlayback();
      assert.ok(await playing());
    } else {
      await scrollToChapter(0.36);
      await page.waitForFunction(() => document.querySelector("#film").paused);
      assert.equal(await page.isVisible("#weave"), false);
    }
    if (mode === "desktop")
      assert.deepEqual(await page.evaluate(() => window.passes), {
        threads: 30000,
        opening: 60000,
        click: 60000,
        scroll: 60000,
      });
    const toggle = page.locator("#menu");
    const origin = await toggle.boundingBox();
    const shortcut = await page.locator("#download-jump").boundingBox();
    assert.ok(shortcut.x + shortcut.width < origin.x, "The Download shortcut belongs left of the menu");
    assert.ok(Math.abs(width - origin.x - origin.width - gaps[1]) < 0.1);
    await page.locator("#download-jump").evaluate((button) => {
      window.shortcutFades = [];
      button.addEventListener("transitionrun", (event) => {
        if (event.propertyName === "opacity" && !event.pseudoElement)
          window.shortcutFades.push(button.inert);
      });
    });
    const checkDrawerLayer = async (open) => {
      const button = page.locator("header #download-jump");
      assert.deepEqual(await button.boundingBox(), shortcut);
      assert.equal(
        await button.evaluate((el) => {
          const { x, y, width, height } = el.getBoundingClientRect();
          const top = document.elementFromPoint(x + width / 2, y + height / 2);
          return top.closest("#navigation nav") ? "drawer" : top.closest("button")?.id;
        }),
        open ? "drawer" : "download-jump",
      );
      assert.deepEqual(await page.evaluate(() => window.shortcutFades), []);
    };
    const checkScrollFade = async (hidden) => {
      await page.waitForFunction((hidden) => {
        const el = document.querySelector("#download-jump");
        const style = getComputedStyle(el);
        return (
          el.inert === hidden &&
          style.opacity === (hidden ? "0" : "1") &&
          style.visibility === (hidden ? "hidden" : "visible")
        );
      }, hidden);
      assert.deepEqual(await toggle.boundingBox(), origin);
      assert.deepEqual(
        await page.evaluate(() => window.shortcutFades.splice(0)),
        mode === "reduce" ? [] : [hidden],
      );
    };
    const waitForClose = () => page.waitForSelector("#navigation", { state: "hidden" });
    for (const method of ["toggle", "escape"]) {
      await press("#menu");
      assert.equal(await toggle.getAttribute("aria-expanded"), "true");
      assert.equal(await toggle.getAttribute("aria-label"), "Close navigation");
      assert.equal(await page.evaluate(() => document.activeElement.id), "menu");
      assert.deepEqual(await toggle.boundingBox(), origin);
      if (mode === "reduce") {
        assert.equal(
          await page.locator("#navigation").evaluate((el) => el.getAnimations({ subtree: true }).length),
          0,
        );
      }
      await page.locator("#navigation").evaluate(async (el) => {
        await Promise.all(el.getAnimations({ subtree: true }).map((animation) => animation.finished));
      });
      await checkDrawerLayer(true);
      assert.deepEqual(
        await toggle.locator("span").evaluateAll((bars) => bars.map((bar) => getComputedStyle(bar).rotate)),
        ["45deg", "-45deg"],
      );
      const panel = await page.locator("dialog nav").boundingBox();
      assert.ok(Math.abs(panel.x + panel.width - width) < 1);
      if (method === "toggle") {
        assert.equal((await page.locator('dialog nav [data-jump="0"]').innerText()).trim(), "Spellwake");
        assert.equal(
          await page.locator('.progress [data-jump="0"]').getAttribute("aria-label"),
          "Spellwake",
        );
        const links = page.locator("dialog nav a");
        assert.deepEqual(
          await links.evaluateAll((entries) =>
            entries.map((link) => [link.innerText.trim(), link.href, link.target]),
          ),
          [
            ["Policy & Terms", agreementUrl, "_blank"],
            ["Crucible", crucibleUrl, "_blank"],
            ["Discord", "https://discord.gg/KBquKDGFuA", "_blank"],
            ["Patreon", "https://patreon.spellwake.com/join", "_blank"],
          ],
        );
        const cuts = page.locator(".drawer-items > * + *");
        assert.equal(await cuts.count(), 8);
        assert.ok(
          await cuts.evaluateAll((items) =>
            items.every((item) => {
              const cut = getComputedStyle(item, "::before");
              return cut.height === "1px" && cut.backgroundImage.startsWith("linear-gradient");
            }),
          ),
        );
        for (const link of await links.all()) await link.click({ trial: true });
      }
      if (method === "escape") await page.keyboard.press("Escape");
      else await press("#menu");
      await waitForClose();
      await checkDrawerLayer(false);
      assert.equal(await toggle.getAttribute("aria-expanded"), "false");
      assert.equal(await toggle.getAttribute("aria-label"), "Open navigation");
      assert.equal(await page.evaluate(() => document.activeElement.id), "menu");
    }
    await scrollToChapter(4);
    await checkScrollFade(true);
    await press("#menu");
    await page.keyboard.press("Escape");
    await waitForClose();
    assert.equal(await page.isVisible("#download-jump"), false);
    await scrollToChapter(0);
    await checkScrollFade(false);
    const policy = page.getByRole("dialog", { name: "Policy & Terms" });
    const reader = policy.getByRole("tabpanel");
    const beforePolicy = await page.evaluate(() => window.scrollY);
    const wasPlaying = await playing();
    await press("#menu");
    await press("#policy-link");
    await policy.waitFor();
    await waitForClose();
    assert.equal(page.url(), url);
    assert.equal(page.context().pages().length, 1);
    assert.equal(await playing(), false);
    const agreement = reader.getByRole("heading", { name: "Community agreement", exact: true });
    await agreement.waitFor();
    await policy.getByRole("img", { name: "Spellwake" }).evaluate((img) => img.decode());
    assert.ok(await reader.evaluate((el) => el.clientHeight > 0 && el.scrollHeight > el.clientHeight));
    // Let the last keyboard scroll delta land before switching documents.
    await reader.evaluate((pane) => {
      pane.addEventListener(
        "scrollend",
        () => {
          window.policyScrolled = true;
        },
        { once: true },
      );
    });
    await reader.press("End");
    await page.waitForFunction(() => window.policyScrolled);
    assert.ok(await reader.evaluate((el) => el.scrollTop > 0));
    await policy.getByRole("tab", { name: "Community agreement" }).press("ArrowRight");
    await reader.getByRole("heading", { name: "Privacy policy", exact: true }).waitFor();
    assert.equal(await reader.evaluate((el) => el.scrollTop), 0);
    const terms = policy.getByRole("tab", { name: "Terms & conditions" });
    if (mobile) await terms.tap();
    else await terms.click();
    await reader.getByRole("heading", { name: "Terms & conditions", exact: true }).waitFor();
    assert.equal(await page.evaluate(() => window.scrollY), beforePolicy);
    if (mobile) await policy.getByRole("button", { name: "Close Policy & Terms" }).tap();
    else await page.keyboard.press("Escape");
    await policy.waitFor({ state: "detached" });
    assert.equal(await page.evaluate(() => document.activeElement.id), "menu");
    assert.equal(await page.evaluate(() => window.scrollY), beforePolicy);
    if (wasPlaying) await page.waitForFunction(() => !document.querySelector("#film").paused);
    await press("#menu");
    await press("#policy-link");
    await agreement.waitFor();
    await policy.getByRole("button", { name: "Close Policy & Terms" }).click();
    await policy.waitFor({ state: "detached" });
    const portfolios = new Map([
      ["Johannes Voss", "https://www.artstation.com/algenpfleger"],
      ["Seb McKinnon", "https://www.sebmckinnon.com/illustration"],
      ["Chippy", "https://www.chippyworks.com/"],
    ]);
    const checkUnderline = async (link, label = link) => {
      const underline = (el) => {
        const style = getComputedStyle(el, "::before");
        return [
          new DOMMatrix(style.transform).a,
          parseFloat(style.transformOrigin),
          style.transitionDuration,
          style.backgroundColor === getComputedStyle(el).color,
        ];
      };
      const duration = mode === "reduce" ? "0s" : "0.25s";
      assert.deepEqual(await label.evaluate(underline), [0, 0, duration, true]);
      await link.hover();
      await label.evaluate(async (el) => {
        await Promise.all(el.getAnimations({ subtree: true }).map((animation) => animation.finished));
      });
      assert.deepEqual(await label.evaluate(underline), [1, 0, duration, true]);
    };
    const chapters = [
      ["everyone", "For everyone", "Free forever", "https://discord.gg/KBquKDGFuA"],
      ["free", "Free forever", "Open source", agreementUrl],
      ["open", "Open source", "Download", "https://github.com/Spellwake/spellwake"],
      ["end", "Download", "Back to top"],
    ];
    for (const [i, [name, label, next, href]] of chapters.entries()) {
      await press("#menu");
      const jump = `[data-jump="${i + 1}"]`;
      assert.equal((await page.locator("dialog nav " + jump).innerText()).trim(), label);
      assert.equal(await page.locator(".progress " + jump).getAttribute("aria-label"), label);
      await press("dialog nav " + jump);
      await waitForClose();
      if (name === "end") {
        await page.waitForSelector("#downloads[open]");
        await press(".close-downloads");
        await page.waitForSelector("#downloads", { state: "hidden" });
      }
      await page.waitForFunction(
        (selector) => document.querySelector(selector).style.opacity === "1",
        "." + name,
      );
      await page.waitForFunction(
        (i) => document.querySelector('.progress [aria-current="true"]').dataset.jump === String(i),
        i + 1,
      );
      assert.equal(
        await page.locator("." + name + " h2").textContent(),
        name === "end" ? "Spellwake" : label + ".",
      );
      assert.equal(await prompt.innerText(), next);
      assert.deepEqual(await page.locator("#advance").boundingBox(), footerBox);
      await page.waitForFunction(() =>
        [...document.querySelectorAll(".credit")].every(
          (el) => getComputedStyle(el).opacity === (el.ariaHidden === "false" ? "1" : "0"),
        ),
      );
      if (artists[i]) {
        assert.equal(await credit.textContent(), "Background art by " + artists[i]);
        const portfolio = portfolios.get(artists[i]);
        const artistLink = page.locator(".credits").getByRole("link");
        assert.equal(await artistLink.count(), portfolio ? 1 : 0);
        if (portfolio) {
          assert.equal(await artistLink.innerText(), artists[i]);
          assert.equal(await artistLink.getAttribute("href"), portfolio);
          assert.equal(await artistLink.getAttribute("target"), "_blank");
          assert.equal(await artistLink.getAttribute("rel"), "noopener noreferrer");
          if (!mobile) await checkUnderline(artistLink);
          await artistLink.click({ trial: true });
        }
        const brush = await credit.locator("svg[aria-hidden=true]").boundingBox();
        assert.equal(brush.width, 10.5);
        assert.equal(brush.height, 10.5);
        const type = await credit.evaluate((el) => {
          const style = getComputedStyle(el);
          return [
            style.fontFamily.split(",")[0],
            style.fontSize,
            style.fontWeight,
            style.lineHeight,
            style.gap,
          ];
        });
        assert.deepEqual(type, ['"Plus Jakarta Sans"', "10.5px", "500", "10.5px", "5px"]);
        const bounds = await credit.boundingBox();
        const tabs = await page.locator(".progress").boundingBox();
        assert.ok(Math.abs(bounds.x + bounds.width / 2 - width / 2) < 1);
        const creditInset = height - bounds.y - bounds.height;
        assert.ok(Math.abs(creditInset - Math.max(10, gaps[2] / 2 + 3.5)) < 1);
        if (tabs) assert.ok(bounds.y > tabs.y + tabs.height / 2);
        const nextLabel = await prompt.boundingBox();
        assert.ok(bounds.x + bounds.width <= nextLabel.x || bounds.y >= nextLabel.y + nextLabel.height);
      } else {
        assert.equal(await credit.count(), 0);
      }
      if (href) {
        const link = page.locator("." + name + " a");
        assert.equal(await link.getAttribute("href"), href);
        if (!mobile) await checkUnderline(link, link.locator("span"));
        await link.click({ trial: true });
        if (name === "free") {
          const position = await page.evaluate(() => window.scrollY);
          await press("#agreement-link");
          await agreement.waitFor();
          await policy.getByRole("button", { name: "Close Policy & Terms" }).click();
          await policy.waitFor({ state: "detached" });
          assert.equal(await page.evaluate(() => window.scrollY), position);
          assert.equal(await page.evaluate(() => document.activeElement.id), "agreement-link");
        }
      }
      const inside = await page.evaluate((s) => {
        const el = document.querySelector(s),
          r = el.getBoundingClientRect();
        return [
          r.x >= -1,
          r.right <= innerWidth + 1,
          r.top >= document.querySelector("header").getBoundingClientRect().bottom,
          r.bottom <= document.querySelector("footer").getBoundingClientRect().top,
          document.documentElement.scrollWidth <= innerWidth,
        ];
      }, "." + name);
      assert.ok(inside.every(Boolean), mode + " " + name + " bounds " + inside);
      if (mode === "fallback" && i === 0) {
        // A small reversal at the midpoint should keep the name faded out
        // without retriggering the navigation or flashing the prior credit.
        await scrollToChapter(1.49);
        await page.waitForFunction(() => document.querySelector(".credits").style.opacity === "0");
        await scrollToChapter(1.51);
        await page.waitForFunction(() => Number(document.querySelector(".free").style.opacity) > 0.045);
        assert.equal(await prompt.innerText(), "Free forever");
        assert.equal(await page.locator(".credits").evaluate((el) => getComputedStyle(el).opacity), "0");
        assert.ok(await page.locator(".credits").evaluate((el) => el.inert));
        await scrollToChapter(1.32);
        await page.waitForFunction(() => Number(document.querySelector(".credits").style.opacity) > 0.25);
        if (artists[0]) assert.equal(await credit.textContent(), "Background art by " + artists[0]);
      }
    }
    assert.equal(
      await page.locator(".end .tagline").innerText(),
      "An unofficial open-source digital tabletop for MTG.",
    );
    assert.equal(
      await page.locator(".end h2").evaluate((el) => getComputedStyle(el).fontFamily.split(",")[0]),
      "Lora",
    );
    assert.equal(await page.isVisible("#download-jump"), false);
    assert.deepEqual(await toggle.boundingBox(), origin);
    assert.equal(await page.isVisible("#downloads"), false);
    if (useGL) {
      const x = width / 2;
      const y = height * (mobile ? 0.28 : 0.27);
      const tapMark = () => (mobile ? page.touchscreen.tap(x, y) : page.mouse.click(x, y));
      const startProbe = () =>
        page.evaluate(() => {
          window.markProbe = { peak: 0, frames: 0, start: window.performance.now() };
        });
      const measureClicks = async (count, gap) => {
        await startProbe();
        for (let i = 0; i < count; i++) {
          if (i > 0) await page.waitForTimeout(gap);
          await tapMark();
        }
        const end = await page.evaluate(() => window.performance.now());
        await page.waitForFunction((end) => {
          const probe = window.markProbe;
          return probe.frames >= 14 && window.performance.now() - end > 750 && probe.current < 0.31;
        }, end);
        return page.evaluate(() => window.markProbe.peak);
      };
      await startProbe();
      await page.waitForFunction(() => window.markProbe.current < 0.27);
      if (!mobile) {
        await page.mouse.move(x, y);
        await page.waitForFunction(() => window.markProbe.current > 0.28);
      }
      const single = await measureClicks(1, 0);
      assert.ok(single > 0.285 && single < 0.325, "Single burst radius " + single);
      // Hold the click count constant so only the interval can change the peak.
      const slow = await measureClicks(5, 350);
      const fast = await measureClicks(5, 95);
      assert.ok(slow > single && fast > slow + 0.045, "Burst radii " + [single, slow, fast]);
      if (!mobile) {
        await startProbe();
        await page.mouse.down();
        // Check for fresh motion well after the initial click would have settled.
        await page.waitForFunction(() => {
          const probe = window.markProbe;
          return (
            probe.frames >= 20 && window.performance.now() - probe.start > 1400 && probe.current > 0.296
          );
        });
        assert.ok((await page.evaluate(() => window.markProbe.peak)) < 0.325, "Hold grew the burst");
        await page.mouse.up();
        await page.waitForFunction(() => window.markProbe.current < 0.294);
        await page.mouse.move(10, 10);
      }
      await page.waitForFunction(() => window.markProbe.current < 0.27);
      await page.evaluate(() => {
        window.markProbe = null;
      });
    }
    const downloads = page.getByRole("dialog", { name: "Download", exact: true });
    const devices = downloads.locator(".platform-toggle");
    const detectedId = "device-" + platform.toLowerCase();
    const currentDevice = downloads.getByRole("button", { expanded: true });
    const panel = downloads.getByRole("region");
    const appLink = panel.locator("li:first-child a");
    const beforeDownload = await page.evaluate(() => scrollY);
    await press("#download");
    await downloads.waitFor();
    await checkBrandMotion(".download-head .brand-mark");
    assert.equal(await devices.first().getAttribute("id"), detectedId);
    assert.equal(await currentDevice.getAttribute("id"), detectedId);
    assert.ok(await currentDevice.evaluate((el) => el === document.activeElement));
    assert.equal(await downloads.getByText(/Open in browser|Open Spellwake/).count(), 0);
    await page.keyboard.press("ArrowUp");
    assert.ok(await devices.last().evaluate((el) => el === document.activeElement));
    assert.equal(await currentDevice.getAttribute("id"), detectedId);
    await page.keyboard.press("Home");
    await page.keyboard.press("Enter");
    assert.equal(await currentDevice.count(), 0);
    assert.equal(await panel.count(), 0);
    for (const device of ["windows", "mac", "linux", "iphone", "android"]) {
      await press("#device-" + device);
      assert.equal(await currentDevice.getAttribute("id"), "device-" + device);
      await downloads.evaluate(async (el) => {
        await Promise.allSettled(
          el.getAnimations({ subtree: true }).map((animation) => animation.finished),
        );
      });
      assert.equal(await panel.getAttribute("id"), "install-" + device);
      assert.ok(await downloads.evaluate((el) => el.scrollWidth <= el.clientWidth));
      if (device === "iphone" || device === "android") {
        assert.equal(await panel.getByRole("link").count(), 1);
        assert.equal(await appLink.getAttribute("target"), "_blank");
        assert.equal(await appLink.getAttribute("rel"), "noopener noreferrer");
        assert.equal(
          await appLink.getAttribute("href"),
          `https://app.spellwake.com/install/?device=${device}`,
        );
        assert.equal(await panel.locator("li").count(), 3);
        const actions = panel.locator('li strong:has(svg[aria-hidden="true"])');
        assert.deepEqual(
          (await actions.allInnerTexts()).map((label) => label.trim()),
          device === "iphone"
            ? ["Share", "Add to Home Screen"]
            : ["More", "Install and create shortcut", "Add to Home screen", "Install"],
        );
        assert.match(await panel.innerText(), device === "iphone" ? /Safari/ : /Chrome/);
        assert.match(await panel.innerText(), /Add to Home [Ss]creen/);
        assert.doesNotMatch(await panel.innerText(), /PWA/);
        const browserName = device === "iphone" ? "Safari" : "Chrome";
        assert.equal(await appLink.innerText(), "app.spellwake.com");
        assert.equal(await panel.locator("li").first().innerText(), `Open app.spellwake.com in ${browserName}.`);
        await appLink.click({ trial: true });
      } else {
        const links = panel.getByRole("link");
        assert.equal(await panel.locator(".package-info:visible").count(), await links.count());
        if (!(await links.count()))
          assert.match(await panel.innerText(), /aren’t available yet|isn’t available yet/);
        for (const link of await links.all()) {
          assert.match(
            await link.getAttribute("href"),
            /^https:\/\/github\.com\/Spellwake\/spellwake\/releases\/download\//,
          );
          await link.click({ trial: true });
        }
      }
    }
    if (mobile) await press(".close-downloads");
    else await page.keyboard.press("Escape");
    await downloads.waitFor({ state: "hidden" });
    await page.waitForFunction(() => document.activeElement.id === "download");
    await downloads.locator(".brand-mark svg").waitFor({ state: "detached" });
    assert.equal(await page.evaluate(() => scrollY), beforeDownload);
    await press("#download");
    assert.equal(await devices.first().getAttribute("id"), detectedId);
    assert.equal(await currentDevice.getAttribute("id"), detectedId);
    await page.mouse.click(5, 5);
    await downloads.waitFor({ state: "hidden" });
    const browserLink = page.getByRole("link", { name: "Open in browser" });
    assert.equal(await browserLink.getAttribute("href"), "https://app.spellwake.com/");
    await browserLink.click({ trial: true });
    assert.ok(await page.isVisible("#advance.back svg:last-child"));
    assert.deepEqual(
      await page.evaluate(() => Array.from(window.footerTransitions).sort()),
      mode === "reduce"
        ? []
        : [
            "advance:opacity",
            ...(artists.some(Boolean) ? ["credit:filter", "credit:opacity"] : []),
            "prompt:opacity",
            "sound:opacity",
          ],
    );
    await press(".brand");
    if (useGL) {
      await page.waitForFunction(
        () => document.querySelector(".prompts span:not([aria-hidden=true])")?.textContent === "Skip intro",
      );
      assert.equal(await page.isVisible(".interface"), false);
      if (mobile) await page.keyboard.press("Escape");
      else {
        await page.keyboard.press("Tab");
        assert.equal(await page.evaluate(() => document.activeElement.id), "skip");
        await page.keyboard.press("Enter");
      }
    }
    if (mode === "reduce") assert.equal(await playing(), false);
    else await page.waitForFunction(() => !document.querySelector("#film").paused);
    // The portable copy embeds every image except the online-only Scryfall artwork.
    assert.equal(await page.locator("#ranks .portrait[hidden][data-crop]:not([src])").count(), 3);
    assert.equal(await page.locator("#fan .card[hidden] img[data-face]:not([src])").count(), 7);
    assert.ok(
      await page
        .locator("img:not(#ranks .portrait, #fan .card img)")
        .evaluateAll((images) => images.every((image) => image.naturalWidth > 0)),
    );
    await page.waitForSelector('.progress [data-jump="0"][aria-current="true"]', { state: "attached" });
    // A click must move both the scroll position and the rendered scene directly.
    await page.evaluate(() => {
      window.visitedChapters = [];
      const tabs = document.querySelector(".progress");
      new MutationObserver(() => {
        window.visitedChapters.push(Number(tabs.querySelector('[aria-current="true"]').dataset.jump));
      }).observe(tabs, { subtree: true, attributeFilter: ["aria-current"] });
    });
    const checkJump = async (selector, destination) => {
      await press(selector);
      await page.waitForFunction(
        (i) => document.querySelector('.progress [aria-current="true"]').dataset.jump === String(i),
        destination,
      );
      const result = await page.evaluate(
        (i) => ({
          distance: Math.abs(scrollY - ((document.documentElement.scrollHeight - innerHeight) * i) / 4),
          chapters: window.visitedChapters.splice(0),
        }),
        destination,
      );
      assert.ok(result.distance < 1, selector + " missed the scroll position");
      assert.deepEqual(result.chapters, [destination], selector + " showed another chapter");
    };
    await checkJump("#download-jump", 4);
    await downloads.waitFor();
    assert.equal(await currentDevice.getAttribute("id"), detectedId);
    await page.keyboard.press("Escape");
    await downloads.waitFor({ state: "hidden" });
    await page.waitForSelector("#download-jump", { state: "hidden" });
    assert.ok(await page.isVisible("#download"));
    if (!mobile) assert.equal(await page.evaluate(() => document.activeElement.id), "download");
    assert.equal(await page.isVisible("#downloads"), false);
    await page.keyboard.press("Tab");
    assert.ok(await browserLink.evaluate((el) => el === document.activeElement));
    if (await page.isVisible(".progress")) {
      await checkJump('.progress [data-jump="1"]', 1);
      // A second selection can arrive before a transition's first snapshot.
      await page.evaluate(() => {
        for (const i of [2, 4, 1]) document.querySelector(`.progress [data-jump="${i}"]`).click();
      });
      await page.evaluate(() => document.activeViewTransition?.finished);
      assert.equal(await page.locator('.progress [aria-current="true"]').getAttribute("data-jump"), "1");
      await page.evaluate(() => window.visitedChapters.splice(0));
      await checkJump('.progress [data-jump="3"]', 3);
      await checkJump('.progress [data-jump="0"]', 0);
      assert.equal(await prompt.innerText(), "Scroll");
      await checkJump('.progress [data-jump="4"]', 4);
    }
    await press("#menu");
    assert.deepEqual(await toggle.boundingBox(), origin);
    await checkJump('#navigation [data-jump="0"]', 0);
    await waitForClose();
    assert.equal(await prompt.innerText(), "Scroll");
    await press("#menu");
    await checkJump('#navigation nav [data-jump="4"]', 4);
    await waitForClose();
    await downloads.waitFor();
    await press(".close-downloads");
    await downloads.waitFor({ state: "hidden" });
    await page.mouse.move(width / 2, height / 2);
    await page.mouse.wheel(0, -height * 8);
    await page.waitForFunction(() => scrollY === 0);
    if (useGL) await checkPlayback();
    else {
      await page.waitForFunction(() => document.querySelector("#film").style.opacity === "1");
      await checkPicture(page, width, height);
    }
    assert.ok(await page.isVisible(".interface"));
    assert.equal(await prompt.innerText(), "Scroll");
    assert.equal(await credit.count(), 0);
    if (mode === "fallback") {
      // A broken illustration should leave its own scene in place without a credit.
      for (const [i, [name]] of chapters.slice(0, 3).entries()) {
        await scrollToChapter(i + 1);
        await page.waitForFunction((s) => document.querySelector(s).style.opacity === "1", "." + name);
        const layer = page.locator(".land").nth(i);
        await layer.evaluate((el) => {
          const image = el.querySelector("img");
          if (image) image.src = "data:image/jpeg;base64,AA==";
        });
        await page.waitForFunction(
          (i) => !document.querySelectorAll(".land")[i].classList.contains("has-art"),
          i,
        );
        assert.equal(await credit.count(), 0);
        assert.equal(await layer.locator("img:visible").count(), 0);
        assert.equal(await layer.evaluate((el) => getComputedStyle(el, "::after").display), "none");
        const background = (el) => getComputedStyle(el).background;
        if (name === "free") {
          assert.equal(
            await layer.evaluate((el) => getComputedStyle(el).backgroundColor),
            "rgb(255, 255, 255)",
          );
        } else
          assert.equal(await layer.evaluate(background), await page.locator("#world").evaluate(background));
      }
    }
    assert.deepEqual(errors, []);
    console.log(mode, width, height, "passed");
    await page.close();
  }
  const plain = await browser.newPage({ javaScriptEnabled: false, offline: true });
  await plain.goto(new URL("./dist/index.html", import.meta.url).href);
  assert.equal(await plain.locator("#policy-link").getAttribute("data-module"), "./policy.js");
  await plain.locator("noscript a").click({ trial: true });
  await plain.close();
  console.log("Static fallback passed");
} finally {
  await browser.close();
}

await checkSoundPreference(true);
await checkSoundPreference(false);
