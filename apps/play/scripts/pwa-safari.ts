/** Loopback-only Safari probe for a disposable CI iPhone simulator. */
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { randomUUID } from "node:crypto";
import { promisify } from "node:util";
import { preview } from "vite";

const execFileAsync = promisify(execFile);

export interface OpenSimulatorUrlOptions {
  attempts?: number;
  isStarted: () => boolean;
  sleep?: (ms: number) => Promise<void>;
  log?: (message: string) => void;
}

export async function openSimulatorUrlWithRetry(
  openUrl: () => Promise<void>,
  options: OpenSimulatorUrlOptions,
): Promise<void> {
  const attempts = options.attempts ?? 3;
  const { isStarted } = options;
  const sleep =
    options.sleep ??
    ((ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)));
  const log = options.log ?? ((message: string) => console.warn(message));

  for (let attempt = 1; attempt <= attempts; ++attempt) {
    if (isStarted()) return;
    let failure: unknown = new Error("Safari did not request the probe URL");
    try {
      await openUrl();
    } catch (error) {
      failure = error;
    }
    // simctl can report success before navigation or time out while Safari
    // is still launching. Only retry if the browser never reached the server.
    for (let i = 0; i < 30 && !isStarted(); i++) {
      await sleep(1000);
    }
    if (isStarted()) return;
    if (attempt === attempts) throw failure;
    log(`Safari openurl attempt ${attempt}/${attempts}: ${String(failure)}`);
  }
}

// Recover only from a simulator that never navigated. Once Safari requests
// the page, every assertion and timeout from that run is authoritative.
export async function launchSafariDevice<T>(
  candidates: T[],
  launch: (phone: T) => Promise<void>,
  shutdown: (phone: T) => Promise<void>,
  started: () => boolean,
): Promise<T> {
  const phones = candidates.slice(0, 2);
  assert(phones.length, "Install an iPhone simulator runtime on the runner");
  for (const [index, phone] of phones.entries()) {
    try {
      await launch(phone);
      return phone;
    } catch (error) {
      if (started()) return phone;
      await shutdown(phone);
      if (started() || index === phones.length - 1) throw error;
      console.warn(
        "Safari never reached the server. Booting a fresh simulator.",
      );
    }
  }
  throw new Error("No available iPhone simulator");
}

// This function runs in Mobile Safari. The iframe loads the unmodified build.
async function probe() {
  function progress(step: string) {
    void fetch(location.pathname + "?step=" + encodeURIComponent(step)).catch(
      () => {},
    );
  }
  progress("running");
  const frame = document.querySelector("iframe")!;
  async function waitFor(text: string) {
    for (let i = 0; i < 240; ++i) {
      if (
        frame.contentDocument?.body?.textContent
          ?.toLowerCase()
          .includes(text.toLowerCase())
      )
        return;
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
    throw Error("Safari did not render " + text);
  }
  if (!/iPhone.*Safari/.test(navigator.userAgent))
    throw Error("Expected iPhone Safari");
  await waitFor("Sign in to Spellwake");
  progress("sign-in");
  const doc = frame.contentDocument!;
  if (doc.documentElement.scrollWidth > frame.clientWidth + 1)
    throw Error("Sign-in overflow");
  const url = doc.querySelector<HTMLLinkElement>('link[rel="manifest"]')!.href;
  const manifest = await (await fetch(url)).json();
  if (manifest.display !== "standalone" || manifest.start_url !== "/")
    throw Error("Invalid launch settings");
  const icon = new Image();
  icon.src = doc.querySelector<HTMLLinkElement>(
    'link[rel="apple-touch-icon"]',
  )!.href;
  await icon.decode();
  if (icon.naturalWidth !== 180 || icon.naturalHeight !== 180)
    throw Error("Invalid touch icon");
  progress("metadata");
  const button = [...doc.querySelectorAll("button")].find((el) =>
    el.textContent?.includes("Sign up"),
  );
  if (!button) throw Error("No sign-up button");
  button.click();
  await waitFor("Sign up for Spellwake");
  progress("sign-up");
  frame.src = "/privacy";
  await waitFor("Privacy Policy");
}

export async function safari(root: string, outDir: string) {
  assert(
    process.env.GITHUB_ACTIONS === "true" && process.platform === "darwin",
  );
  const sim = async (...args: string[]) =>
    (
      await execFileAsync("xcrun", ["simctl", ...args], {
        encoding: "utf8",
        timeout: 180000,
      })
    ).stdout;
  const devices: Record<
    string,
    { name: string; udid: string; state: string }[]
  > = JSON.parse(await sim("list", "devices", "available", "--json")).devices;
  const phones = Object.entries(devices)
    .filter(([runtime]) => runtime.includes(".iOS-"))
    .sort(([a], [b]) => b.localeCompare(a, "en", { numeric: true }))
    .flatMap(([, list]) => list)
    .filter(
      (device) =>
        device.name.startsWith("iPhone") && device.state === "Shutdown",
    );
  type Phone = (typeof phones)[number];
  const shutdown = async (phone: Phone) => {
    try {
      await sim("shutdown", phone.udid);
    } catch {
      // A failed boot can leave the simulator stopped.
    }
  };
  let active: Phone | undefined;
  const path = "/" + randomUUID();
  let started = false;
  let settled = false;
  let resolveResult!: (result: string) => void;
  const result = new Promise<string>((resolve) => {
    resolveResult = resolve;
  });
  const done = (value: string) => {
    if (settled) return;
    settled = true;
    resolveResult(value);
  };
  const server = await preview({
    root,
    configFile: false,
    build: { outDir },
    preview: { host: "127.0.0.1", port: 0 },
    plugins: [
      {
        name: "safari-loopback-check",
        configurePreviewServer(server) {
          server.middlewares.use((req, res, next) => {
            if (req.method === "GET" && req.url?.startsWith(path + "?step=")) {
              const step = req.url.slice(path.length + 6);
              if (
                ["running", "sign-in", "metadata", "sign-up"].includes(step)
              ) {
                console.log("Safari progress:", step);
              }
              res.writeHead(204).end();
              return;
            }
            if (req.url !== path) return next();
            if (req.method === "GET" && !started) {
              started = true;
              console.log("Safari requested the probe page");
            }
            if (req.method === "POST") {
              let message = "";
              req.on("data", (data) => {
                message += data;
              });
              req.on("end", () => {
                res.end();
                done(message);
              });
              return;
            }
            res.setHeader("Content-Type", "text/html");
            res.end(`<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">
            <iframe style="position:fixed;inset:0;width:100%;height:100%;border:0" src="/"></iframe>
            <script>
              const report = body => fetch(location.pathname, { method: "POST", body });
              (${probe.toString()})().then(() => report("pass"), error => report(String(error)));
            </script>`);
          });
        },
      },
    ],
  });
  try {
    const targetUrl = new URL(path, server.resolvedUrls!.local[0]).href;
    active = await launchSafariDevice(
      phones,
      async (phone) => {
        console.log("Launching Safari on", phone.name);
        await sim("bootstatus", phone.udid, "-b");
        // Boot completion alone does not mean the browser can accept a URL.
        // Warm it separately so a slow first launch cannot lose the request.
        await sim("launch", phone.udid, "com.apple.mobilesafari");
        await openSimulatorUrlWithRetry(
          async () => {
            await sim("openurl", phone.udid, targetUrl);
          },
          { isStarted: () => started || settled },
        );
      },
      shutdown,
      () => started || settled,
    );
    // Three sequential page checks each allow 60s. Leave time for initial
    // script startup, manifest fetching and icon decoding on a cold simulator.
    const timeout = setTimeout(() => done("Safari probe timed out"), 240_000);
    const outcome = await result;
    clearTimeout(timeout);
    assert.equal(outcome, "pass", outcome);
    console.log(
      "iPhone Safari passed launch, manifest, touch icon, layout, registration navigation and deep link.",
    );
  } finally {
    await server.close();
    if (active) await shutdown(active);
  }
}
