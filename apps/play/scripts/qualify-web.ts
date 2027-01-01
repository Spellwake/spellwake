/** Run with Node after web:build. Exercises the actual production worker on loopback. */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, devices, expect, webkit, type Page } from "@playwright/test";
import { preview } from "vite";
import {
  DESCRIPTION,
  PLAY,
  PUBLIC_PLAY_ROUTES,
  TITLE,
} from "./product-copy.ts";
import { verifyInstalledResume } from "./qualify-resume.ts";

const root = fileURLToPath(new URL("../", import.meta.url));
const outDir = resolve(root, process.argv[2] ?? "dist");
// Serve a new version at the real URL without touching the build on disk.
const worker = readFileSync(resolve(outDir, "sw.js"), "utf8");
const nextCache = "spellwake-shell-next";
let rollout = false;
let updateUnavailable = false;
let failedChecks = 0;
const server = await preview({
  root,
  build: { outDir },
  configFile: false,
  preview: { host: "127.0.0.1", port: 0 },
  plugins: [
    {
      name: "simulate-rollout",
      configurePreviewServer(server) {
        server.middlewares.use((req, res, next) => {
          if (!rollout || req.url !== "/sw.js") return next();
          if (updateUnavailable) {
            failedChecks++;
            res.writeHead(503, { "Cache-Control": "no-store" });
            res.end();
            return;
          }
          res.writeHead(200, {
            "Content-Type": "text/javascript",
            "Cache-Control": "no-cache",
          });
          res.end(worker.replace(/spellwake-shell-[0-9a-f]{16}/, nextCache));
        });
      },
    },
  ],
});

async function verifyMetadata(page: Page) {
  const home = await page.request.get("/");
  assert.equal(home.status(), 200);
  const html = await home.text();
  assert.ok(html.includes(`rel="canonical" href="${PLAY}"`));
  assert.ok(html.includes(`property="og:image" content="${PLAY}og-image.png"`));
  assert.ok(
    html.includes(`name="twitter:image" content="${PLAY}og-image.png"`),
  );
  const title = TITLE;
  assert.ok(html.includes(`<title>${title}</title>`));
  for (const tag of ['property="og:title"', 'name="twitter:title"']) {
    assert.ok(html.includes(`${tag} content="${title}"`));
  }
  for (const tag of [
    'name="description"',
    'name="twitter:description"',
    'property="og:description"',
  ]) {
    assert.ok(html.includes(`${tag} content="${DESCRIPTION}"`));
  }
  for (const route of PUBLIC_PLAY_ROUTES) {
    const sub = await page.request.get(`/${route.slug}/`);
    assert.equal(sub.status(), 200);
    const subHtml = await sub.text();
    const expectedCanonical = `${PLAY.replace(/\/$/, "")}${route.path}`;
    const escapedTitle = route.title.replaceAll("&", "&amp;");
    assert.ok(subHtml.includes(`rel="canonical" href="${expectedCanonical}"`));
    assert.ok(subHtml.includes(`<title>${escapedTitle}</title>`));
  }
  const image = await (await page.request.get("/og-image.png")).body();
  assert.deepEqual(
    [image.readUInt32BE(16), image.readUInt32BE(20)],
    [1200, 630],
  );
  const robots = await (await page.request.get("/robots.txt")).text();
  assert.ok(robots.includes(`Sitemap: ${PLAY}sitemap.xml`));
  assert.ok(robots.includes("Disallow: /sign-in"));
  const sitemap = await (await page.request.get("/sitemap.xml")).text();
  assert.ok(sitemap.includes(`<loc>${PLAY}</loc>`));
  assert.ok(sitemap.includes(`<loc>${PLAY}crucible</loc>`));
  const response = await page.request.get("/site.webmanifest");
  assert.match(
    response.headers()["content-type"] ?? "",
    /^application\/manifest\+json/,
  );
  const manifest = await response.json();
  assert.equal(manifest.description, DESCRIPTION);
  assert.equal(manifest.display, "standalone");
  for (const key of ["start_url", "scope", "id"])
    assert.equal(manifest[key], "/");
  for (const size of [180, 192, 512]) {
    const src = size === 180 ? "/apple-touch-icon.png" : `/icon-${size}.png`;
    if (size !== 180)
      assert.ok(
        manifest.icons.some((icon: { src: string }) => icon.src === src),
      );
    const icon = await (await page.request.get(src)).body();
    assert.deepEqual(
      [icon.readUInt32BE(16), icon.readUInt32BE(20)],
      [size, size],
    );
  }
}

async function simulatePrompt(
  page: Page,
  outcome: "accepted" | "dismissed",
  guide = true,
) {
  const intercepted = await page.evaluate((choice) => {
    const event = Object.assign(
      new Event("beforeinstallprompt", { cancelable: true }),
      {
        async prompt() {
          document.body.dataset.prompted = "yes";
        },
        userChoice: Promise.resolve({ outcome: choice }),
      },
    );
    delete document.body.dataset.prompted;
    return !dispatchEvent(event);
  }, outcome);
  assert.ok(intercepted);
  assert.equal(await page.locator("body").getAttribute("data-prompted"), null);
  await page.getByRole("button", { name: "Install Spellwake" }).tap();
  assert.equal(await page.locator("body").getAttribute("data-prompted"), "yes");
  if (guide) {
    assert.ok(await page.locator("#status").evaluate((el) => el === document.activeElement));
    assert.equal(
      await page.locator("#android").isVisible(),
      outcome === "dismissed",
    );
  }
}

async function verifyInterruptedLaunch(page: Page) {
  await page.route("**/assets/app-*.js", (route) => route.abort(), {
    times: 1,
  });
  const animations: string[] = [];
  page.on("request", (request) => {
    if (request.url().includes("logo-morph.")) animations.push(request.url());
  });
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/sign-in", { waitUntil: "domcontentloaded" });
  await page.getByText("Reconnecting to Spellwake…").waitFor();
  await page.locator('input[type="email"]').waitFor();
  assert.equal(new URL(page.url()).pathname, "/sign-in");
  assert.deepEqual(animations, []);
  await page.emulateMedia({ reducedMotion: "no-preference" });
}

async function verifyWaitingUpdate(page: Page) {
  const firstEmail = page.locator('input[type="email"]');
  await firstEmail.fill("first@example.org");
  const other = await page.context().newPage();
  await other.goto("/sign-in", { waitUntil: "domcontentloaded" });
  const email = other.locator('input[type="email"]');
  await email.fill("player@example.org");
  const oldController = await other.evaluateHandle(
    () => navigator.serviceWorker.controller,
  );
  const oldCache = await other.evaluate(async () =>
    (await caches.keys()).find((key) => key.startsWith("spellwake-shell-")),
  );
  assert.ok(oldCache && oldCache !== nextCache);
  await page.context().setOffline(true);
  await other.waitForFunction(() => !navigator.onLine);
  rollout = true;
  const replacement = page
    .context()
    .waitForEvent("serviceworker", { timeout: 12000 });
  await page.context().setOffline(false);
  const next = await replacement;
  assert.equal(next.url(), new URL("/sw.js", page.url()).href);
  await expect.poll(() => other.evaluate(async () =>
    (await navigator.serviceWorker.getRegistration())?.waiting?.state,
  )).toBe("installed");
  // Another open tab can keep the old worker alive across reloads. The
  // waiting worker must distinguish this build's entry from an obsolete one.
  assert.deepEqual(
    await other.evaluate(async () => {
      const staged = (await navigator.serviceWorker.getRegistration())!.waiting!;
      const entry = document.querySelector<HTMLScriptElement>('script[type="module"][src]')!;
      const check = (entry: string) => new Promise<boolean>((resolve) => {
        const { port1, port2 } = new MessageChannel();
        const timer = setTimeout(() => { port1.close(); resolve(false); }, 2000);
        port1.onmessage = ({ data }) => {
          clearTimeout(timer);
          port1.close();
          resolve(data);
        };
        staged.postMessage({ type: "spellwake:check-entry", entry }, [port2]);
      });
      return Promise.all([check(new URL(entry.src).pathname), check("/assets/old.js")]);
    }),
    [true, false],
  );
  assert.equal(
    await other.evaluate(
      (old) => !!old && navigator.serviceWorker.controller === old,
      oldController,
    ),
    true,
  );
  assert.equal(await page.evaluate((key) => caches.has(key), oldCache), true);
  assert.equal(await firstEmail.inputValue(), "first@example.org");
  assert.equal(await email.inputValue(), "player@example.org");
  await page.goto("about:blank");
  assert.equal(
    await other.evaluate(
      async () =>
        (await navigator.serviceWorker.getRegistration())?.waiting?.state,
    ),
    "installed",
  );
  await other.close();
  await expect
    .poll(() => next.evaluate(() => caches.keys()))
    .toEqual([nextCache]);
  await page.goto("/sign-in");
  assert.equal(
    await page.evaluate(() => navigator.serviceWorker.controller?.scriptURL),
    next.url(),
  );
  // A later resume during a deployment outage must leave the new version usable.
  await firstEmail.fill("resume@example.org");
  await page.evaluate(() => navigator.serviceWorker.ready.then(() => true));
  updateUnavailable = true;
  await page.clock.setFixedTime(new Date(Date.now() + 16 * 60_000));
  await page.evaluate(() => {
    document.dispatchEvent(new Event("visibilitychange"));
    window.dispatchEvent(new Event("pageshow"));
  });
  await expect.poll(() => failedChecks).toBe(1);
  assert.equal(await firstEmail.inputValue(), "resume@example.org");
  assert.equal(await page.evaluate((key) => caches.has(key), nextCache), true);
  updateUnavailable = false;
  console.log(
    "Reconnect staged the update, both tabs kept their state and a later failed check preserved the app",
  );
}

async function verifyPhoneEntry(page: Page, iphone: boolean) {
  const marks = new Set<string>();
  page.on("request", (request) => {
    const { pathname } = new URL(request.url());
    if (pathname.startsWith("/logo-morph.")) marks.add(pathname);
  });
  await page.goto("/sign-in", { waitUntil: "domcontentloaded" });
  const install = page.getByRole("button", { name: "Install Spellwake" });
  await install.waitFor();
  await page.waitForLoadState("load");
  assert.deepEqual(
    [...marks],
    [iphone ? "/logo-morph.webp" : "/logo-morph.webm"],
  );
  const email = page.locator('input[type="email"]');
  assert.ok(
    await email.evaluate(
      (el) => parseFloat(getComputedStyle(el).fontSize) >= 16,
    ),
  );
  await email.fill("player@example.org");
  // Simulate a keyboard which shrinks only the visual viewport, as on iOS.
  await page.evaluate(() => {
    Object.defineProperty(visualViewport!, "height", {
      value: 335,
      configurable: true,
    });
    visualViewport!.dispatchEvent(new Event("resize"));
  });
  await page.waitForFunction(() => {
    const field = document
      .querySelector('input[type="email"]')!
      .getBoundingClientRect();
    const action = document
      .querySelector('button[type="submit"]')!
      .getBoundingClientRect();
    return field.top >= 0 && action.bottom <= 336;
  });
  await page.evaluate(() => {
    Reflect.deleteProperty(visualViewport!, "height");
    visualViewport!.dispatchEvent(new Event("resize"));
  });
  await email.blur();
  if (!iphone) await simulatePrompt(page, "dismissed", false);
  await install.tap();
  const drawer = page.getByRole("dialog", { name: "Install Spellwake" });
  await drawer.waitFor();
  assert.match(
    await drawer.innerText(),
    iphone ? /Open as Web App/ : /Install and create shortcut/,
  );
  await page.goBack();
  await drawer.waitFor({ state: "hidden" });
  assert.equal(await email.inputValue(), "player@example.org");
  await install.tap();
  await drawer.waitFor();
  await drawer.getByRole("button", { name: /close/i }).tap();
  await drawer.waitFor({ state: "hidden" });
  assert.equal(await email.inputValue(), "player@example.org");
  const speculative = await page.evaluate(() =>
    performance
      .getEntriesByType("resource")
      .filter(({ name }) => /\/(models|materials)\//.test(name))
      .map(({ name }) => name),
  );
  assert.deepEqual(speculative, []);
  if (!iphone) {
    await simulatePrompt(page, "accepted", false);
    await install.waitFor({ state: "detached" });
  }
  await page.addInitScript(() =>
    Object.defineProperty(navigator, "standalone", { value: true }),
  );
  await page.reload({ waitUntil: "domcontentloaded" });
  await email.waitFor();
  assert.equal(await install.count(), 0);
  if (!iphone) {
    await email.fill("player@example.org");
    await page.context().setOffline(true);
    const status = page.getByText("You’re offline. Reconnect to save changes.");
    await status.waitFor();
    await page.context().setOffline(false);
    await status.waitFor({ state: "hidden" });
    assert.equal(await email.inputValue(), "player@example.org");
  }
}

async function verifyOffline(page: Page) {
  await page.waitForFunction(() => !!navigator.serviceWorker.controller);
  await page.reload();
  await page.evaluate(async () => {
    await fetch("/release.json");
    await fetch("/logo.svg?test=private");
  });
  await page.waitForFunction(async () => {
    const cache = await caches.open((await caches.keys())[0]!);
    return (await cache.keys()).some((entry) => entry.url.endsWith(".js"));
  });
  const files = await page.evaluate(async () => {
    const cache = await caches.open((await caches.keys())[0]!);
    return (await cache.keys()).map((request) => request.url);
  });
  for (const file of files) {
    const url = new URL(file);
    assert.equal(url.search, "");
    assert.match(
      url.pathname,
      /^\/(logo\.svg|fonts\/lora\.woff2|assets\/.+\.(js|css))$/,
    );
  }
  await page.context().setOffline(true);
  await page.goto("/install/?device=android");
  await page.getByRole("heading", { name: "You’re offline" }).waitFor();
  assert.ok(
    await page
      .locator("img")
      .evaluate(
        (img) => img instanceof HTMLImageElement && img.naturalWidth > 0,
      ),
  );
  assert.equal(await page.getByRole("button", { name: "Try again" }).count(), 0);
  await page.context().setOffline(false);
  await page.getByRole("heading", { name: "Install Spellwake" }).waitFor();
  assert.equal(new URL(page.url()).search, "?device=android");
}

try {
  const baseURL = server.resolvedUrls!.local[0]!;
  // Chromium disables installation in incognito contexts. Use a disposable
  // profile for the browser's own installability check without installing.
  const profile = await chromium.launchPersistentContext("", {
    channel: "chromium",
    baseURL,
  });
  try {
    const page = await profile.newPage();
    await page.goto("/install/?device=android");
    await page.waitForFunction(() => !!navigator.serviceWorker.controller);
    const session = await profile.newCDPSession(page);
    assert.deepEqual((await session.send("Page.getAppManifest")).errors, []);
    assert.deepEqual(
      (await session.send("Page.getInstallabilityErrors")).installabilityErrors,
      [],
    );
    console.log("Chrome manifest and installability passed");
  } finally {
    await profile.close();
  }
  for (const iphone of [true, false]) {
    const browser = iphone
      ? await webkit.launch()
      : await chromium.launch({ channel: "chromium" });
    try {
      const context = await browser.newContext({
        ...devices[iphone ? "iPhone 13" : "Pixel 5"],
        baseURL,
      });
      await context.route("https://**", (route) => route.abort());
      // Service-worker-controlled pages can bypass Playwright's request routes.
      // Keep the optional artwork lookup local across reloads and leave the
      // real service worker in place for the offline and update checks.
      await context.addInitScript(() => {
        const browser: Window = window;
        const fetch = browser.fetch.bind(browser);
        browser.fetch = (input, init) => {
          const url = new URL(
            input instanceof Request ? input.url : input,
            location.href,
          );
          if (
            url.origin === "https://api.scryfall.com" &&
            url.pathname === "/cards/random"
          ) {
            return Promise.resolve(Response.json({}));
          }
          return fetch(input, init);
        };
      });
      const page = await context.newPage();
      page.setDefaultTimeout(12000);
      const errors: string[] = [];
      page.on("pageerror", (error) => errors.push(error.message));
      if (!iphone) {
        await verifyMetadata(page);
        await verifyInterruptedLaunch(page);
      }
      // Device detection takes priority over a link shared from another phone.
      await page.goto(
        iphone ? "/install/?device=android" : "/install/?device=iphone",
      );
      const steps = page.locator(iphone ? "#iphone" : "#android");
      await steps.waitFor();
      assert.equal(await page.getByRole("link", { name: "Open in browser" }).count(), 0);
      assert.equal(await steps.locator("li").count(), 3);
      assert.equal(await steps.locator("svg").count(), iphone ? 2 : 4);
      assert.match(
        await steps.innerText(),
        iphone ? /Open as Web App/ : /Install and create shortcut/,
      );
      assert.ok(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= innerWidth,
        ),
      );
      if (!iphone) {
        await simulatePrompt(page, "dismissed");
        await simulatePrompt(page, "accepted");
        await page.getByText("Open Spellwake from your Home Screen.").waitFor();
        await verifyOffline(page);
      }
      await verifyPhoneEntry(page, iphone);
      if (!iphone) await verifyWaitingUpdate(page);
      const launch = page.waitForRequest(
        (request) =>
          request.isNavigationRequest() &&
          new URL(request.url()).pathname === "/",
      );
      await page.goto("/install/", { waitUntil: "commit" });
      await launch;
      assert.deepEqual(errors, []);
      console.log(
        iphone
          ? "iPhone WebKit passed"
          : "Android Chromium, offline recovery and metadata passed",
      );
    } finally {
      await browser.close();
    }
  }
} finally {
  await server.close();
}
await verifyInstalledResume();
