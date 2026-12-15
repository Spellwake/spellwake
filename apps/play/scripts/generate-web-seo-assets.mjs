#!/usr/bin/env node
import { existsSync } from "node:fs";
import { mkdir, readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { TAGLINE } from "./product-copy.ts";

const require = createRequire(import.meta.url);
const { chromium } = require("@playwright/test");

/**
 * Generates release-ready web SEO & icon PNGs from the canonical approved
 * `logo.svg` without forking its paths:
 * - `favicon-32x32.png` (32x32)
 * - `apple-touch-icon.png` (180x180, opaque full-bleed for iOS)
 * - `icon-192.png` (192x192, PWA manifest)
 * - `icon-512.png` (512x512, PWA manifest)
 * - `og-image.png` (1200x630, Discord / iMessage / Twitter / Open Graph)
 *
 * Uses Node (never Bun, which hangs Playwright stdio pipes on Windows).
 * Defaults to writing into `~/.cache/sw-app-runtime` (served in local dev and
 * ready to export to `Spellwake/spellwake-assets` under `approved/app-runtime/app/`).
 */
const outFlagIdx = process.argv.indexOf("--out");
const outDir =
  outFlagIdx >= 0 && process.argv[outFlagIdx + 1]
    ? resolve(process.argv[outFlagIdx + 1])
    : join(homedir(), ".cache", "sw-app-runtime");

const logoCandidates = [
  join(homedir(), ".cache", "sw-app-runtime", "logo.svg"),
  resolve("apps/play/public/logo.svg"),
  resolve("assets/logo/logo.svg"),
];
const logoPath = logoCandidates.find((p) => existsSync(p));
if (!logoPath) {
  console.error("Could not locate canonical logo.svg in runtime cache or workspace.");
  process.exit(1);
}
const logoSvg = await readFile(logoPath, "utf8");
await mkdir(outDir, { recursive: true });

const iconHtml = (size, rounded) => `<!doctype html>
<html>
<head><meta charset="utf-8" /><style>
  html, body { margin: 0; padding: 0; width: ${size}px; height: ${size}px; background: transparent; overflow: hidden; }
  .tile {
    width: ${size}px;
    height: ${size}px;
    display: flex;
    align-items: center;
    justify-content: center;
    background: linear-gradient(155deg, #2b2e35 0%, #12151c 65%, #070d14 100%);
    border-radius: ${rounded ? Math.round(size * 0.22) : 0}px;
  }
  .tile svg {
    width: ${Math.round(size * 0.62)}px;
    height: ${Math.round(size * 0.72)}px;
    display: block;
    filter: drop-shadow(0 ${Math.max(1, Math.round(size * 0.02))}px ${Math.max(2, Math.round(size * 0.06))}px rgba(0,0,0,0.55));
  }
</style></head>
<body><div class="tile">${logoSvg}</div></body>
</html>`;

// Use the same local typefaces as the website so rendering never depends on a font CDN.
const lora = await readFile(
  new URL("../../control-gallery/fixtures/fonts/lora.woff2", import.meta.url),
  "base64",
);
const jakarta = await readFile(
  require.resolve("@fontsource-variable/plus-jakarta-sans/files/plus-jakarta-sans-latin-wght-normal.woff2"),
  "base64",
);

const ogHtml = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<style>
  @font-face {
    font-family: Lora;
    src: url(data:font/woff2;base64,${lora}) format("woff2");
    font-weight: 400 700;
  }
  @font-face {
    font-family: "Plus Jakarta Sans";
    src: url(data:font/woff2;base64,${jakarta}) format("woff2");
    font-weight: 200 800;
  }
  body {
    margin: 0;
    height: 100vh;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    background:
      radial-gradient(ellipse 50% 55% at 50% 99%, #88613880, transparent),
      radial-gradient(ellipse 64% 94% at 50% 120%, #2a445b, #101d2a 72%, transparent),
      radial-gradient(ellipse 32% 65% at 50% 0%, #45301f75, transparent),
      #070d14;
  }
  h1 {
    display: flex;
    align-items: center;
    gap: 24px;
    margin: 0;
    font: 500 180px/1.12 Lora, serif;
    letter-spacing: -0.02em;
    color: #f7f1e6;
  }
  h1 img {
    width: 136px;
    transform: translateY(-4px);
  }
  p {
    margin: 24px 0 18px;
    font: 450 23.8px/1.5 "Plus Jakarta Sans", sans-serif;
    color: #d2d0cf;
  }
</style>
</head>
<body>
  <h1><img alt="" src="data:image/svg+xml;base64,${Buffer.from(logoSvg).toString("base64")}">Spellwake</h1>
  <p>${TAGLINE}</p>
</body>
</html>`;

let browser;
try {
  browser = await chromium.launch({ channel: "msedge", headless: true });
} catch {
  browser = await chromium.launch({ headless: true });
}

try {
  const icons = [
    { name: "favicon-32x32.png", size: 32, rounded: true },
    { name: "apple-touch-icon.png", size: 180, rounded: false },
    { name: "icon-192.png", size: 192, rounded: false },
    { name: "icon-512.png", size: 512, rounded: false },
  ];

  for (const item of icons) {
    const page = await browser.newPage({
      viewport: { width: item.size, height: item.size },
      deviceScaleFactor: 1,
    });
    await page.setContent(iconHtml(item.size, item.rounded), {
      waitUntil: "load",
    });
    await page.screenshot({
      path: join(outDir, item.name),
      omitBackground: item.rounded,
    });
    await page.close();
  }

  const ogPage = await browser.newPage({
    viewport: { width: 1200, height: 630 },
    deviceScaleFactor: 1,
  });
  await ogPage.setContent(ogHtml, { waitUntil: "load" });
  await ogPage.evaluate(() => document.fonts.ready);
  await ogPage.screenshot({ path: join(outDir, "og-image.png") });
  await ogPage.close();

  console.info(`Generated 5 web SEO/icon PNGs in ${outDir}`);
} finally {
  await browser.close();
}
