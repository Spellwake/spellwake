/** Exercise the built web bundle on loopback. No sign-ins, store credentials or external devices. */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import {
  _android,
  chromium,
  devices,
  expect,
  webkit,
  type Page,
} from "@playwright/test";
import { build, preview } from "vite";
import {
  interruptedAndroidAsset,
  waitForAndroidNetwork,
} from "./pwa-android.ts";
import { safari } from "./pwa-safari.ts";

const target = process.argv[2] ?? "profiles";
const root = fileURLToPath(new URL("..", import.meta.url));
const outDir = fileURLToPath(
  new URL("../../../target/pwa-web", import.meta.url),
);
if (target === "profiles") {
  // Use the normal signed-out flow without connecting to hosted services.
  process.env.VITE_SUPABASE_URL = "http://127.0.0.1:58241";
  process.env.VITE_APPLICATION_API_URL = "http://127.0.0.1:58242";
  process.env.VITE_SUPABASE_PUBLISHABLE_KEY = "sb_publishable_local_stand_in";
  await build({
    root,
    mode: "web",
    build: { outDir, emptyOutDir: true },
    logLevel: "warn",
  });
}
async function check() {
  if (target === "safari") return safari(root, outDir);
  const server = await preview({
    build: { outDir },
    root,
    configFile: false,
    preview: { host: "127.0.0.1", port: 0 },
  });
  const origin = server.resolvedUrls!.local[0]!;
  const navigation = { waitUntil: "domcontentloaded" } as const;

  // Page timeouts do not cover Playwright assertions. Give interactions
  // their own deadline, and cold app launches the emulator startup budget.
  const interactionMs = 15_000;
  const launchMs = 30_000;
  const mobileExpect = expect.configure({ timeout: interactionMs });

  async function fits(page: Page) {
    await mobileExpect
      .poll(() =>
        page.evaluate(
          () => document.documentElement.scrollWidth - window.innerWidth,
        ),
      )
      .toBeLessThanOrEqual(1);
  }

  async function mobile(
    page: Page,
    platform: "Android" | "iPhone",
    rotate: boolean,
  ) {
    const errors: string[] = [];
    page.on("pageerror", (error) => {
      errors.push(error.message);
      console.error(platform, "page error:", error.message);
    });
    let networkChanged = false;
    page.on("requestfailed", (request) => {
      if (
        interruptedAndroidAsset(
          origin,
          request.url(),
          request.resourceType(),
          request.failure()?.errorText,
        )
      ) {
        networkChanged = true;
      }
      if (
        ["document", "script", "stylesheet"].includes(request.resourceType())
      ) {
        console.warn(
          platform,
          request.resourceType(),
          new URL(request.url()).pathname,
          request.failure()?.errorText,
        );
      }
    });
    page.setDefaultTimeout(interactionMs);
    page.setDefaultNavigationTimeout(launchMs);
    const signIn = page.getByRole("heading", { name: "Sign in to Spellwake" });
    async function launch(path: string) {
      const start = Date.now();
      const response = await page.goto(origin + path, navigation);
      assert(response?.ok(), `Launch /${path} returned ${response?.status()}`);
      // DOMContentLoaded precedes lazy route loading and the first app render.
      await mobileExpect(signIn).toBeVisible({ timeout: launchMs });
      console.log(`${platform} /${path} ready in ${Date.now() - start}ms`);
    }
    if (target === "android") {
      const ready = async () => {
        const start = Date.now();
        await waitForAndroidNetwork(async () => {
          try {
            const response = await page.goto(
              origin + "favicon-32x32.png?probe=" + Date.now(),
              {
                waitUntil: "load",
                timeout: 5000,
              },
            );
            assert(
              response?.ok(),
              `Android network probe returned ${response?.status()}`,
            );
            return await page.evaluate(() => navigator.onLine);
          } catch (error) {
            if (
              /net::ERR_(NETWORK_CHANGED|INTERNET_DISCONNECTED)\b/.test(
                String(error),
              )
            )
              return false;
            throw error;
          }
        });
        console.info(
          `Android loopback and network ready after ${Date.now() - start}ms`,
        );
        networkChanged = false;
      };
      await ready();
      try {
        await launch("sign-in");
      } catch (error) {
        // Only the first navigation, before any interaction. Never clear page
        // errors, repeat an assertion-only failure, or retry a later flow.
        if (!networkChanged || errors.length) throw error;
        console.warn(
          "Network changed during initial Android asset load. Rechecking connectivity.",
        );
        await ready();
        await launch("sign-in");
      }
    } else {
      await launch("sign-in");
    }
    await fits(page);
    const ua = await page.evaluate(() => navigator.userAgent);
    assert(ua.includes(platform), ua);
    assert(await page.evaluate(() => isSecureContext));
    await mobileExpect(page.locator('meta[name="viewport"]')).toHaveAttribute(
      "content",
      /viewport-fit=cover/,
    );
    await mobileExpect(page.locator('link[rel="manifest"]')).toHaveAttribute(
      "href",
      "/site.webmanifest",
    );
    await mobileExpect(
      page.locator('meta[name="apple-mobile-web-app-capable"]'),
    ).toHaveAttribute("content", "yes");
    await mobileExpect(
      page.locator('meta[name="apple-mobile-web-app-title"]'),
    ).toHaveAttribute("content", "Spellwake");
    const manifest = await page.evaluate(async () => {
      const response = await fetch(
        document.querySelector<HTMLLinkElement>('link[rel="manifest"]')!.href,
      );
      if (!response.ok) throw Error("Missing manifest");
      return response.json();
    });
    assert.equal(manifest.name, "Spellwake");
    assert.equal(manifest.display, "standalone");
    assert.equal(new URL(manifest.start_url, origin).href, origin);
    for (const size of [180, 192, 512]) {
      const src =
        size === 180
          ? await page
              .locator('link[rel="apple-touch-icon"]')
              .getAttribute("href")
          : manifest.icons.find(
              (icon: { sizes: string }) => icon.sizes === `${size}x${size}`,
            )?.src;
      assert(
        src && new URL(src, origin).origin === new URL(origin).origin,
        `Missing local icon ${size}`,
      );
      assert.deepEqual(
        await page.evaluate(async (url: string) => {
          const image = new Image();
          image.src = url;
          await image.decode();
          return [image.naturalWidth, image.naturalHeight];
        }, src),
        [size, size],
      );
    }
    const email = page.getByRole("textbox", { name: "Email" });
    const visibleHeight = () =>
      page.evaluate(() => Math.round(visualViewport?.height ?? innerHeight));
    const initialHeight = await visibleHeight();
    await email.fill("invalid@");
    await page.getByRole("button", { name: "Login with Email" }).tap();
    await mobileExpect(
      page.getByText("Enter a valid email address."),
    ).toBeVisible();
    // Validation refocuses the field. Dismiss the keyboard before scrolling
    // to Sign up so the entry scroller doesn't pan back to the email field.
    await mobileExpect(email).toBeFocused();
    await email.blur();
    await mobileExpect
      .poll(visibleHeight)
      .toBeGreaterThanOrEqual(initialHeight);
    await page.getByRole("button", { name: /Sign up$/i }).tap();
    await mobileExpect(
      page.getByRole("heading", { name: "Sign up for Spellwake" }),
    ).toBeVisible();
    await fits(page);
    await page.goto(origin + "privacy", navigation);
    const privacy = page.getByRole("tab", {
      name: "Privacy policy",
      selected: true,
    });
    await mobileExpect(privacy).toBeVisible();
    if (rotate) {
      const { width, height } = page.viewportSize()!;
      await page.setViewportSize({ width: height, height: width });
    }
    await fits(page);
    await page.getByRole("tab", { name: "Terms & conditions" }).tap();
    await page.waitForURL("**/terms", navigation);
    await page.reload(navigation);
    await mobileExpect(
      page.getByRole("tab", { name: "Terms & conditions", selected: true }),
    ).toBeVisible();
    await page.goBack(navigation);
    await mobileExpect(privacy).toBeVisible();
    await launch("");
    assert.deepEqual(errors, []);
    console.log(
      `${platform} passed manifest, icons, launch, forms, touch navigation and reload. ${ua}`,
    );
  }

  async function installed() {
    // Install only into an isolated Linux CI profile, never a developer's desktop.
    assert(
      process.env.GITHUB_ACTIONS === "true" && process.platform === "linux",
    );
    const context = await chromium.launchPersistentContext("", {
      channel: "chromium",
      headless: false,
    });
    try {
      const tab = context.pages()[0] ?? (await context.newPage());
      await tab.goto(origin, navigation);
      await expect(
        tab.getByRole("heading", { name: "Sign in to Spellwake" }),
      ).toBeVisible();
      const session = await context.newCDPSession(tab);
      const manifestId = origin;
      await session.send("PWA.install", { manifestId });
      try {
        // CDP installs default to opening in a tab. Select the app window
        // and verify the actual launched page's display mode.
        await session.send("PWA.changeAppUserSettings", {
          manifestId,
          displayMode: "standalone",
        });
        const opened = context.waitForEvent("page", { timeout: 20000 });
        await session.send("PWA.launch", { manifestId });
        const page = await opened;
        await page.waitForFunction(
          () => matchMedia("(display-mode: standalone)").matches,
          null,
          { timeout: 15000 },
        );
        await expect(
          page.getByRole("heading", { name: "Sign in to Spellwake" }),
        ).toBeVisible();
        console.log(
          "Chromium installed and launched Spellwake in standalone mode.",
        );
      } finally {
        await session.send("PWA.uninstall", { manifestId });
      }
    } finally {
      await context.close();
    }
  }

  async function android() {
    const serial = process.env.ANDROID_SERIAL;
    assert(
      serial && /^emulator-\d+$/.test(serial),
      "An isolated Android emulator is required",
    );
    const adb = (...args: string[]) =>
      execFileSync("adb", ["-s", serial, ...args]);
    const port = "tcp:" + new URL(origin).port;
    adb("reverse", port, port);
    try {
      const devices = await _android.devices({ omitDriverInstall: true });
      const emulator = devices.find((device) => device.serial() === serial);
      assert(emulator && devices.length === 1, "Expected only the CI emulator");
      try {
        emulator.setDefaultTimeout(60000);
        const context = await emulator.launchBrowser({
          hasTouch: true,
          viewport: null,
        });
        await mobile(await context.newPage(), "Android", false);
      } finally {
        await emulator.close();
      }
    } finally {
      adb("reverse", "--remove", port);
    }
  }

  try {
    if (target === "profiles") {
      for (const [engine, device, platform] of [
        [chromium, "Pixel 7", "Android"],
        [webkit, "iPhone 15", "iPhone"],
      ] as const) {
        const browser = await engine.launch();
        try {
          await mobile(
            await browser.newPage({
              ...devices[device],
              hasTouch: true,
              isMobile: true,
            }),
            platform,
            true,
          );
        } finally {
          await browser.close();
        }
      }
    } else if (target === "install") await installed();
    else if (target === "android") await android();
    else throw Error("Unknown PWA check");
  } finally {
    await server.close();
  }
}

await check();
