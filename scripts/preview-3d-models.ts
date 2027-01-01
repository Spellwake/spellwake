#!/usr/bin/env bun
/**
 * Local interactive 3D Studio showcasing every 3D & visual model created here:
 * - All 23 canonical 3D sealed Magic product models (covering all 22 product lines)
 * - Variable display box sizes (4, 12, 18, 24, 30, 36, 60 packs) and pouch profiles (slim, standard, thick, vintage)
 * - All 11 WebGL2 card foil shaders, Neon Ink colorways, Pattern Foil lattices,
 *   Serialized Double-Rainbow plaques, border colors, and square corners (CED/CEI)
 * - Live on-the-fly Mint-on-Open product cracking with ordered card inspection
 *
 * Run: bun run scripts/preview-3d-models.ts
 */

import { homedir } from "node:os";
import { join } from "node:path";

const PORT = Number(process.env.PORT || 4193);
const runtime = process.env.SPELLWAKE_DEV_RUNTIME_ASSETS_DIR || join(homedir(), ".cache/sw-app-runtime");
const models = process.env.SPELLWAKE_SEALED_MODELS_DIR;

const buildResult = await Bun.build({
  entrypoints: ["scripts/preview-3d-models-client.ts"],
  target: "browser",
  format: "esm",
  minify: false,
});

if (!buildResult.success) {
  for (const log of buildResult.logs) {
    console.error(log);
  }
  process.exit(1);
}

const bundleJs = await buildResult.outputs[0]!.text();

const HTML = `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Spellwake 3D Studio · 23 Sealed Product Models &amp; 11 Foil Shaders</title>
  <style>
    :root {
      --bg: #0a0d13;
      --panel: #121722;
      --panel-hover: #182030;
      --border: rgba(255, 255, 255, 0.08);
      --border-active: rgba(229, 184, 75, 0.78);
      --text: #eef2f9;
      --muted: #9aa7bd;
      --gold: #e5b84b;
    }
    * { box-sizing: border-box; }
    body {
      margin: 0;
      background: radial-gradient(circle at 50% 0%, #151c2c 0%, var(--bg) 56%);
      color: var(--text);
      font-family: Inter, ui-sans-serif, system-ui, -apple-system, Segoe UI, Roboto, sans-serif;
      min-height: 100vh;
    }
    .page {
      max-width: 1360px;
      margin: 0 auto;
      padding: 24px 22px 64px;
    }
    header {
      display: flex;
      justify-content: space-between;
      align-items: flex-end;
      gap: 16px;
      flex-wrap: wrap;
      margin-bottom: 20px;
      border-bottom: 1px solid var(--border);
      padding-bottom: 14px;
    }
    h1 {
      margin: 0;
      font-size: 1.45rem;
      letter-spacing: -0.02em;
    }
    .eyebrow {
      font-size: 0.72rem;
      letter-spacing: 0.14em;
      text-transform: uppercase;
      color: var(--gold);
      margin-bottom: 4px;
      font-weight: 600;
    }
    .subtitle {
      margin: 4px 0 0;
      color: var(--muted);
      font-size: 0.88rem;
    }
    .hero {
      display: grid;
      grid-template-columns: minmax(280px, 420px) 1fr;
      gap: 22px;
      background: linear-gradient(160deg, rgba(24, 32, 49, 0.94), rgba(14, 18, 28, 0.96));
      border: 1px solid var(--border);
      border-radius: 16px;
      padding: 18px;
      margin-bottom: 30px;
      align-items: center;
      box-shadow: 0 20px 50px rgba(0, 0, 0, 0.55);
    }
    @media (max-width: 820px) {
      .hero { grid-template-columns: 1fr; }
    }
    #hero-canvas-host {
      width: 100%;
      height: 340px;
      border-radius: 12px;
      background: radial-gradient(circle at 50% 45%, rgba(229, 184, 75, 0.1), rgba(7, 10, 15, 0.95) 70%);
      border: 1px solid var(--border);
      cursor: grab;
      overflow: hidden;
      display: flex;
      align-items: center;
      justify-content: center;
      position: relative;
    }
    #hero-canvas-host:active { cursor: grabbing; }
    .foil-hero-wrap {
      width: 225px;
      aspect-ratio: 63 / 88;
      position: relative;
      border-radius: 11px;
      overflow: hidden;
      box-shadow: 0 18px 46px rgba(0, 0, 0, 0.72);
    }
    .foil-hero-wrap.square { border-radius: 0; }
    .foil-hero-canvas {
      display: block;
      width: 100%;
      height: 100%;
    }
    .hero-info h2 {
      margin: 0 0 6px;
      font-size: 1.35rem;
    }
    .hero-info p {
      margin: 0 0 12px;
      color: var(--muted);
      font-size: 0.88rem;
      line-height: 1.45;
    }
    .hint {
      font-size: 0.75rem;
      color: var(--muted);
      margin-top: 10px;
    }
    .toolbar {
      display: flex;
      flex-wrap: wrap;
      gap: 7px;
      align-items: center;
    }
    .pill {
      appearance: none;
      background: rgba(255, 255, 255, 0.045);
      color: var(--text);
      border: 1px solid var(--border);
      border-radius: 999px;
      padding: 6px 12px;
      font-size: 0.78rem;
      font-weight: 500;
      cursor: pointer;
      transition: border-color 140ms ease, background 140ms ease;
    }
    .pill:hover {
      background: rgba(255, 255, 255, 0.1);
      border-color: rgba(255, 255, 255, 0.22);
    }
    .pill.active {
      background: rgba(229, 184, 75, 0.18);
      border-color: var(--border-active);
      color: #ffe39b;
    }
    .slider-pill {
      display: inline-flex;
      align-items: center;
      gap: 10px;
      background: rgba(255, 255, 255, 0.045);
      border: 1px solid var(--border);
      border-radius: 999px;
      padding: 5px 13px;
      font-size: 0.78rem;
    }
    .slider-pill input { accent-color: var(--gold); }
    section {
      margin-bottom: 38px;
    }
    .section-head {
      display: flex;
      justify-content: space-between;
      align-items: center;
      flex-wrap: wrap;
      gap: 12px;
      margin-bottom: 14px;
    }
    .section-head h3 {
      margin: 0;
      font-size: 1.08rem;
    }
    .grid {
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(188px, 1fr));
      gap: 13px;
    }
    .foil-grid {
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(162px, 1fr));
      gap: 13px;
    }
    .model-card {
      appearance: none;
      text-align: left;
      background: var(--panel);
      border: 1px solid var(--border);
      border-radius: 14px;
      padding: 10px;
      color: var(--text);
      cursor: pointer;
      display: flex;
      flex-direction: column;
      gap: 8px;
      transition: transform 140ms ease, border-color 140ms ease, background 140ms ease;
    }
    .model-card:hover {
      background: var(--panel-hover);
      transform: translateY(-2px);
      border-color: rgba(255, 255, 255, 0.2);
    }
    .model-card.selected {
      border-color: var(--border-active);
      box-shadow: 0 0 0 1px rgba(229, 184, 75, 0.35), 0 12px 28px rgba(0, 0, 0, 0.38);
    }
    .thumb {
      width: 100%;
      aspect-ratio: 1 / 1;
      border-radius: 10px;
      background: radial-gradient(circle at 50% 45%, rgba(255, 255, 255, 0.05), rgba(7, 9, 14, 0.85) 75%);
      display: block;
    }
    .foil-thumb-wrap {
      width: 100%;
      aspect-ratio: 63 / 88;
      border-radius: 8px;
      overflow: hidden;
      position: relative;
      background: #0a0d12;
    }
    .foil-thumb-wrap.square { border-radius: 0; }
    .foil-thumb-img {
      width: 100%;
      height: 100%;
      object-fit: cover;
      display: block;
    }
    .foil-badge {
      position: absolute;
      top: 7px;
      left: 7px;
      padding: 2px 7px;
      border-radius: 999px;
      background: rgba(8, 11, 16, 0.84);
      border: 1px solid rgba(229, 184, 75, 0.55);
      color: #f6e2b4;
      font-size: 0.65rem;
      font-weight: 700;
      letter-spacing: 0.05em;
      text-transform: uppercase;
    }
    .serial-pill {
      position: absolute;
      bottom: 8px;
      left: 8px;
      padding: 2px 7px;
      border-radius: 4px;
      background: rgba(14, 11, 6, 0.92);
      border: 1px solid rgba(242, 198, 90, 0.85);
      color: #ffd87a;
      font-size: 0.65rem;
      font-weight: 700;
      letter-spacing: 0.06em;
    }
    .card-name {
      font-weight: 600;
      font-size: 0.88rem;
    }
    .card-sub {
      color: var(--muted);
      font-size: 0.73rem;
      line-height: 1.35;
      margin-top: 2px;
    }
    .new-tag {
      display: inline-block;
      margin-left: 6px;
      padding: 1px 6px;
      border-radius: 999px;
      font-size: 0.63rem;
      font-weight: 700;
      text-transform: uppercase;
      background: rgba(229, 184, 75, 0.2);
      color: #ffd97d;
      border: 1px solid rgba(229, 184, 75, 0.5);
      vertical-align: middle;
    }
  </style>
</head>
<body>
  <div class="page">
    <header>
      <div>
        <div class="eyebrow">Spellwake Procedural 3D &amp; WebGL2 Shader Studio</div>
        <h1>23 Sealed Magic Product Models, Variable Box/Pouch Forms &amp; 11 Card Foil Shaders</h1>
        <p class="subtitle">Click any 3D product or foil card below to inspect live in the top stage. Orbit boxes in 360°, slide Open / Reveal, test box pack counts (4 to 60), and sweep your cursor across live WebGL2 foil shaders.</p>
      </div>
    </header>

    <div class="hero">
      <div id="hero-canvas-host" title="Drag to orbit 3D models or hover to tilt foil cards"></div>
      <div class="hero-info">
        <div class="eyebrow" id="hero-eyebrow">Interactive 3D Inspector</div>
        <h2 id="hero-title">Loading...</h2>
        <p id="hero-subtitle"></p>
        <div id="hero-controls" class="toolbar"></div>
        <div class="hint" id="hero-hint">Drag horizontally or vertically to inspect all angles · Scroll wheel to zoom</div>
      </div>
    </div>

    <section>
      <div class="section-head">
        <h3>All 23 Articulated 3D Sealed Magic Product Models (Covering All 22 Product Lines)</h3>
        <div id="sealed-toolbar" class="toolbar"></div>
      </div>
      <div id="sealed-grid" class="grid"></div>
    </section>

    <section>
      <div class="section-head">
        <h3>Booster Box Sizing (4 to 60 Packs) &amp; Pouch Thickness / Era Profiles</h3>
      </div>
      <div id="variants-grid" class="grid"></div>
    </section>

    <section>
      <div class="section-head">
        <h3>All 11 WebGL2 Card Foil Shaders, Serialized Plaques, Borders &amp; Square Corners</h3>
      </div>
      <div id="foil-grid" class="foil-grid"></div>
    </section>
  </div>
  <script type="module" src="/app.js"></script>
</body>
</html>`;

const server = Bun.serve({
  hostname: "127.0.0.1",
  port: PORT,
  async fetch(req) {
    const url = new URL(req.url);
    // Preview staged GLBs without replacing the installed textures or fonts.
    const model = /^\/models\/sealed\/([a-z0-9_-]+\.glb)$/.exec(url.pathname);
    if (models && model) {
      const file = Bun.file(join(models, model[1]!));
      if (await file.exists()) return new Response(file);
    }
    if (/^\/(?:models\/sealed\/[a-z0-9_-]+\.(?:glb|png|json|bin)|fonts\/(?:cards\/)?[a-z0-9_-]+\.woff2)$/.test(url.pathname)) {
      const file = Bun.file(join(runtime, url.pathname));
      return await file.exists() ? new Response(file) : new Response(null, { status: 404 });
    }
    if (url.pathname === "/app.js") {
      return new Response(bundleJs, {
        headers: {
          "content-type": "application/javascript; charset=utf-8",
          "cache-control": "no-store",
        },
      });
    }
    return new Response(HTML, {
      headers: {
        "content-type": "text/html; charset=utf-8",
        "cache-control": "no-store",
      },
    });
  },
});

console.log(`PREVIEW_3D_READY http://127.0.0.1:${server.port}`);
