#!/usr/bin/env node
import { existsSync } from "node:fs";
import { mkdir, readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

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

const ogHtml = `<!doctype html>
<html>
<head>
<meta charset="utf-8" />
<link rel="preconnect" href="https://fonts.googleapis.com" />
<link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@500&family=Lora:wght@500;600&family=Plus+Jakarta+Sans:wght@400;500;600&display=swap" />
<style>
  * { box-sizing: border-box; }
  html, body {
    margin: 0;
    padding: 0;
    width: 1200px;
    height: 630px;
    overflow: hidden;
    background: #070d14;
    color: #f7f1e6;
    font-family: "Plus Jakarta Sans", system-ui, sans-serif;
  }
  .canvas {
    position: relative;
    width: 1200px;
    height: 630px;
    display: flex;
    align-items: center;
    justify-content: center;
    background:
      radial-gradient(ellipse 68% 64% at 24% 48%, rgba(215, 168, 92, 0.16), transparent 68%),
      radial-gradient(ellipse 58% 58% at 82% 24%, rgba(56, 86, 138, 0.26), transparent 70%),
      radial-gradient(ellipse 52% 48% at 74% 86%, rgba(112, 74, 34, 0.22), transparent 72%),
      linear-gradient(155deg, #0b121d 0%, #070d14 58%, #0a1018 100%);
  }
  .frame {
    position: absolute;
    inset: 28px;
    border-radius: 22px;
    border: 1px solid rgba(248, 234, 204, 0.16);
    background: linear-gradient(180deg, rgba(16, 22, 34, 0.48) 0%, rgba(9, 13, 21, 0.42) 100%);
    box-shadow: inset 0 1px 0 rgba(255, 248, 228, 0.16), 0 28px 80px rgba(0, 0, 0, 0.55);
  }
  .content {
    position: relative;
    z-index: 2;
    display: flex;
    align-items: center;
    gap: 56px;
    padding: 0 92px;
    width: 100%;
  }
  .mark {
    width: 184px;
    height: 214px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    filter: drop-shadow(0 18px 42px rgba(239, 156, 60, 0.24));
  }
  .mark svg {
    width: 184px;
    height: 214px;
    display: block;
  }
  .copy {
    display: flex;
    flex-direction: column;
    gap: 18px;
    max-width: 760px;
  }
  .title {
    font-family: "Lora", Georgia, serif;
    font-size: 86px;
    font-weight: 500;
    line-height: 1.02;
    letter-spacing: -0.02em;
    color: #f7f1e6;
    margin: 0;
  }
  .tagline {
    font-family: "Plus Jakarta Sans", system-ui, sans-serif;
    font-size: 30px;
    font-weight: 400;
    line-height: 1.38;
    color: #d9d0c0;
    margin: 0;
  }
  .meta {
    display: flex;
    align-items: center;
    gap: 14px;
    margin-top: 8px;
  }
  .pill {
    font-family: "IBM Plex Mono", ui-monospace, monospace;
    font-size: 18px;
    font-weight: 500;
    color: #f7e2bb;
    background: rgba(65, 48, 29, 0.42);
    border: 1px solid rgba(232, 196, 122, 0.45);
    border-radius: 999px;
    padding: 8px 18px;
    letter-spacing: 0.01em;
  }
  .subpill {
    font-family: "Plus Jakarta Sans", system-ui, sans-serif;
    font-size: 18px;
    font-weight: 500;
    color: #a69f92;
  }
</style>
</head>
<body>
  <div class="canvas">
    <div class="frame"></div>
    <div class="content">
      <div class="mark">${logoSvg}</div>
      <div class="copy">
        <h1 class="title">Spellwake</h1>
        <p class="tagline">Free, open source MTG for the community. Play any card in Open Play, or collect, trade, and compete with zero pay-to-win.</p>
        <div class="meta">
          <span class="pill">app.spellwake.com</span>
        </div>
      </div>
    </div>
  </div>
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
  await ogPage.setContent(ogHtml, { waitUntil: "networkidle" });
  await ogPage.evaluate(() => document.fonts.ready);
  await ogPage.screenshot({ path: join(outDir, "og-image.png") });
  await ogPage.close();

  console.info(`Generated 5 web SEO/icon PNGs in ${outDir}`);
} finally {
  await browser.close();
}
