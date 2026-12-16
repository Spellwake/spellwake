/** Loopback-only Safari probe for a disposable CI iPhone simulator. */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { preview } from "vite";

// This function runs in Mobile Safari. The iframe loads the unmodified build.
async function probe() {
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
  const button = [...doc.querySelectorAll("button")].find((el) =>
    el.textContent?.includes("Sign up"),
  );
  if (!button) throw Error("No sign-up button");
  button.click();
  await waitFor("Sign up for Spellwake");
  frame.src = "/privacy";
  await waitFor("Privacy Policy");
}

export async function safari(root: string, outDir: string) {
  assert(
    process.env.GITHUB_ACTIONS === "true" && process.platform === "darwin",
  );
  const sim = (...args: string[]) =>
    execFileSync("xcrun", ["simctl", ...args], {
      encoding: "utf8",
      timeout: 180000,
    });
  const devices: Record<
    string,
    { name: string; udid: string; state: string }[]
  > = JSON.parse(sim("list", "devices", "available", "--json")).devices;
  const phone = Object.entries(devices)
    .filter(([runtime]) => runtime.includes(".iOS-"))
    .sort(([a], [b]) => b.localeCompare(a, "en", { numeric: true }))
    .flatMap(([, list]) => list)
    .find(
      (device) =>
        device.name.startsWith("iPhone") && device.state === "Shutdown",
    );
  assert(phone, "Install an iPhone simulator runtime on the runner");
  const path = "/" + randomUUID();
  let done: (result: string) => void;
  const result = new Promise<string>((resolve) => {
    done = resolve;
  });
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
            if (req.url !== path) return next();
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
    console.log("Launching Safari on", phone.name);
    sim("bootstatus", phone.udid, "-b");
    sim(
      "openurl",
      phone.udid,
      new URL(path, server.resolvedUrls!.local[0]).href,
    );
    const timeout = setTimeout(() => done("Safari probe timed out"), 150000);
    const outcome = await result;
    clearTimeout(timeout);
    assert.equal(outcome, "pass", outcome);
    console.log(
      "iPhone Safari passed launch, manifest, touch icon, layout, registration navigation and deep link.",
    );
  } finally {
    await server.close();
    sim("shutdown", phone.udid);
  }
}
