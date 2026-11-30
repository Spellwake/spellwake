#!/usr/bin/env bun
/**
 * Dedicated interactive 3D Studio comparing all 26 locked concept photos side-by-side
 * with their 26 custom-sculpted Spellwake Three.js 3D circular portrait seals:
 * - 12 Bronze, Silver & Gold seals (IV -> III -> II -> I · Row B Knight Chevron)
 * - 8 Platinum & Diamond seals (IV -> III -> II -> I · Row B Knight Chevron) + 1 Mythic (Royal Phoenix Obsidian)
 * - 5 Official Patreon Supporter Seals (Initiate, Adept, Mage, Archmage, Benefactor · compact 6 o'clock D2 coins)
 *
 * Run: bun run scripts/preview-rank-seals.ts
 */

import path from "node:path";

const PORT = Number(process.env.PORT || 4194);
const MESHY_GLB_DIR =
  process.env.SPELLWAKE_MESHY_GLB_DIR ||
  path.resolve(process.cwd(), "work", "meshy-seal-glb");
const MESHY_2D_DIR =
  process.env.SPELLWAKE_MESHY_2D_DIR ||
  path.resolve(process.cwd(), "work", "meshy-seal-2d");

const buildResult = await Bun.build({
  entrypoints: ["scripts/preview-rank-seals-client.ts"],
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
  <title>Spellwake 3D Studio · Concept vs. 3D Comparison (27 Seals)</title>
  <style>
    :root {
      --bg: #080b11;
      --panel: #111622;
      --border: rgba(255, 255, 255, 0.085);
      --border-active: rgba(232, 186, 74, 0.82);
      --text: #eef2f9;
      --muted: #98a6bd;
      --gold: #e8ba4a;
      --accent-soft: rgba(232, 186, 74, 0.14);
      --cyan-soft: rgba(102, 235, 255, 0.13);
    }
    * { box-sizing: border-box; }
    body {
      margin: 0;
      background: radial-gradient(circle at 50% 0%, #151d2e 0%, var(--bg) 56%);
      color: var(--text);
      font-family: Inter, ui-sans-serif, system-ui, -apple-system, Segoe UI, Roboto, sans-serif;
      min-height: 100vh;
    }
    .page {
      max-width: 1480px;
      margin: 0 auto;
      padding: 20px 22px 68px;
    }
    header {
      display: flex;
      justify-content: space-between;
      align-items: flex-end;
      gap: 16px;
      flex-wrap: wrap;
      margin-bottom: 18px;
      border-bottom: 1px solid var(--border);
      padding-bottom: 14px;
    }
    .eyebrow {
      font-size: 0.72rem;
      letter-spacing: 0.14em;
      text-transform: uppercase;
      color: var(--gold);
      margin-bottom: 4px;
      font-weight: 700;
    }
    h1 {
      margin: 0;
      font-size: 1.42rem;
      letter-spacing: -0.02em;
    }
    .subtitle {
      margin: 4px 0 0;
      color: var(--muted);
      font-size: 0.85rem;
    }
    .header-controls {
      display: flex;
      flex-direction: column;
      align-items: flex-end;
      gap: 8px;
    }
    .strip {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }
    .strip-label {
      font-size: 0.7rem;
      text-transform: uppercase;
      letter-spacing: 0.1em;
      color: var(--muted);
      margin-right: 4px;
      font-weight: 600;
    }
    .pill {
      appearance: none;
      border: 1px solid var(--border);
      background: rgba(255, 255, 255, 0.04);
      color: var(--muted);
      padding: 5px 11px;
      border-radius: 999px;
      font-size: 0.76rem;
      font-weight: 600;
      cursor: pointer;
      transition: border-color 140ms ease, background 140ms ease, color 140ms ease;
    }
    .pill:hover {
      border-color: rgba(255, 255, 255, 0.24);
      color: var(--text);
    }
    .pill.active {
      border-color: var(--border-active);
      background: var(--accent-soft);
      color: #ffefc2;
    }
    .hero {
      display: grid;
      grid-template-columns: minmax(250px, 340px) minmax(250px, 340px) 1fr;
      gap: 18px;
      background: linear-gradient(160deg, rgba(22, 30, 46, 0.94), rgba(12, 16, 26, 0.97));
      border: 1px solid var(--border);
      border-radius: 18px;
      padding: 18px;
      margin-bottom: 28px;
      align-items: center;
      box-shadow: 0 22px 54px rgba(0, 0, 0, 0.56);
    }
    @media (max-width: 1080px) {
      .hero { grid-template-columns: 1fr 1fr; }
      .hero-meta { grid-column: 1 / -1; }
    }
    @media (max-width: 680px) {
      .hero { grid-template-columns: 1fr; }
    }
    .hero-stage {
      width: 100%;
      aspect-ratio: 1 / 1;
      border-radius: 14px;
      background: radial-gradient(circle at 50% 48%, rgba(232, 186, 74, 0.07), rgba(11, 14, 22, 0.98) 72%);
      border: 1px solid var(--border);
      overflow: hidden;
      position: relative;
      display: flex;
      align-items: center;
      justify-content: center;
    }
    .hero-stage.interactive { cursor: grab; }
    .hero-stage.interactive:active { cursor: grabbing; }
    .hero-stage img {
      width: 100%;
      height: 100%;
      object-fit: contain;
      display: block;
    }
    .hero-stage canvas {
      display: block;
      width: 100% !important;
      height: 100% !important;
    }
    .stage-badge {
      position: absolute;
      top: 10px;
      left: 10px;
      z-index: 2;
      padding: 3px 9px;
      border-radius: 999px;
      font-size: 0.66rem;
      font-weight: 700;
      letter-spacing: 0.09em;
      text-transform: uppercase;
      background: rgba(8, 11, 17, 0.84);
      border: 1px solid rgba(255, 255, 255, 0.14);
      color: #d8e2f3;
      pointer-events: none;
    }
    .stage-badge.live {
      border-color: rgba(232, 186, 74, 0.45);
      color: #f8d882;
    }
    .hero-meta {
      display: flex;
      flex-direction: column;
      gap: 11px;
      padding-left: 6px;
    }
    .hero-tag {
      display: inline-flex;
      align-self: flex-start;
      padding: 4px 10px;
      border-radius: 999px;
      font-size: 0.72rem;
      letter-spacing: 0.1em;
      text-transform: uppercase;
      font-weight: 700;
      background: var(--accent-soft);
      color: #f8d882;
      border: 1px solid rgba(232, 186, 74, 0.32);
    }
    .hero-title {
      margin: 0;
      font-size: 1.5rem;
      letter-spacing: -0.02em;
    }
    .hero-desc {
      margin: 0;
      color: var(--muted);
      font-size: 0.88rem;
      line-height: 1.5;
    }
    .hero-controls {
      display: flex;
      flex-wrap: wrap;
      gap: 7px;
      align-items: center;
    }
    .section-head {
      display: flex;
      justify-content: space-between;
      align-items: flex-end;
      gap: 14px;
      flex-wrap: wrap;
      margin: 30px 0 12px;
    }
    .section-head h2 {
      margin: 0;
      font-size: 1.1rem;
      letter-spacing: -0.015em;
    }
    .section-head p {
      margin: 3px 0 0;
      color: var(--muted);
      font-size: 0.82rem;
    }
    .matrix-row {
      display: grid;
      grid-template-columns: 88px repeat(4, minmax(0, 1fr));
      gap: 12px;
      align-items: stretch;
      margin-bottom: 12px;
    }
    @media (max-width: 1120px) {
      .matrix-row { grid-template-columns: repeat(2, minmax(0, 1fr)); }
      .row-label { grid-column: 1 / -1; text-align: left; }
    }
    .row-label {
      font-size: 0.8rem;
      font-weight: 800;
      letter-spacing: 0.12em;
      text-transform: uppercase;
      color: #c8d3e6;
      text-align: right;
      padding-right: 6px;
      display: flex;
      align-items: center;
      justify-content: flex-end;
    }
    .mythic-center {
      display: flex;
      justify-content: center;
      margin-top: 16px;
    }
    .mythic-center .card {
      width: min(620px, 100%);
    }
    .grid-5 {
      display: grid;
      grid-template-columns: repeat(3, minmax(0, 1fr));
      gap: 14px;
    }
    @media (max-width: 980px) {
      .grid-5 { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    }
    @media (max-width: 640px) {
      .grid-5 { grid-template-columns: 1fr; }
    }
    .card {
      background: linear-gradient(180deg, rgba(18, 24, 38, 0.94), rgba(10, 13, 21, 0.98));
      border: 1px solid var(--border);
      border-radius: 14px;
      padding: 10px;
      cursor: pointer;
      transition: transform 140ms ease, border-color 140ms ease;
      display: flex;
      flex-direction: column;
      gap: 8px;
    }
    .card:hover {
      transform: translateY(-2px);
      border-color: rgba(255, 255, 255, 0.24);
    }
    .card.selected {
      border-color: var(--border-active);
      box-shadow: 0 0 0 1px rgba(232, 186, 74, 0.35), 0 12px 28px rgba(0, 0, 0, 0.48);
    }
    .compare-pair {
      display: grid;
      grid-template-columns: 1fr 1fr;
      gap: 6px;
    }
    body.mode-3d .compare-pair { grid-template-columns: 1fr; }
    body.mode-3d .pane-concept { display: none; }
    body.mode-concept .compare-pair { grid-template-columns: 1fr; }
    body.mode-concept .pane-3d { display: none; }

    .thumb-pane {
      width: 100%;
      aspect-ratio: 1 / 1;
      border-radius: 9px;
      background: #0d121a;
      border: 1px solid rgba(255, 255, 255, 0.06);
      position: relative;
      overflow: hidden;
      display: flex;
      align-items: center;
      justify-content: center;
    }
    .thumb-pane img {
      width: 100%;
      height: 100%;
      object-fit: contain;
      display: block;
    }
    .pane-tag {
      position: absolute;
      bottom: 4px;
      left: 4px;
      padding: 1px 5px;
      border-radius: 999px;
      font-size: 0.54rem;
      font-weight: 700;
      letter-spacing: 0.07em;
      text-transform: uppercase;
      background: rgba(7, 10, 16, 0.78);
      color: #c7d4ea;
      border: 1px solid rgba(255, 255, 255, 0.12);
      pointer-events: none;
    }
    .pane-3d .pane-tag {
      color: #f8d882;
      border-color: rgba(232, 186, 74, 0.35);
    }
    .card-title {
      font-weight: 700;
      font-size: 0.85rem;
      display: flex;
      justify-content: space-between;
      align-items: center;
      gap: 6px;
    }
    .card-badge {
      font-size: 0.66rem;
      font-weight: 600;
      color: var(--gold);
      background: rgba(232, 186, 74, 0.12);
      padding: 2px 7px;
      border-radius: 999px;
      white-space: nowrap;
    }
    .card-sub {
      color: var(--muted);
      font-size: 0.74rem;
      line-height: 1.32;
    }
    .status-note {
      font-size: 0.74rem;
      color: var(--muted);
    }
  </style>
</head>
<body class="mode-both">
  <div class="page">
    <header>
      <div>
        <div class="eyebrow">Spellwake · Concept Photo vs. Live 3D Model Studio (27 Seals)</div>
        <h1>1 Default Frame, 21 Ranked Seals &amp; 5 Official Patreon Seals</h1>
        <p class="subtitle">
          Compare every locked concept photo directly next to its real-time Three.js 3D model. Click any card to inspect both side-by-side in 360° above.
        </p>
      </div>
      <div class="header-controls">
        <div class="strip" id="gem-mode-strip">
          <span class="strip-label">3D Gems</span>
          <button class="pill active" data-gems="on" type="button">Refractive 3D Gems</button>
          <button class="pill" data-gems="off" type="button">Stock Flat Texture</button>
        </div>
        <div class="strip" id="view-mode-strip">
          <span class="strip-label">View Mode</span>
          <button class="pill active" data-mode="both" type="button">2D WebP + 3D Side-by-Side</button>
          <button class="pill" data-mode="3d" type="button">3D Models Only</button>
          <button class="pill" data-mode="concept" type="button">2D WebP Only</button>
        </div>
        <div class="strip" id="avatar-strip">
          <span class="strip-label">3D Avatar Art</span>
        </div>
      </div>
    </header>

    <section class="hero">
      <div class="hero-stage">
        <span class="stage-badge">Baked 2D WebP (512px)</span>
        <img id="hero-concept-img" src="/meshy-2d/default-unbadged.webp" alt="Baked 2D WebP" />
      </div>
      <div class="hero-stage interactive" id="hero-canvas-host">
        <span class="stage-badge live">Live 3D Model · Drag 360°</span>
      </div>
      <div class="hero-meta">
        <span class="hero-tag" id="hero-tag">Mythic Apex Portrait Seal</span>
        <h2 class="hero-title" id="hero-title">Mythic</h2>
        <p class="hero-desc" id="hero-desc"></p>
        <div class="hero-controls" id="hero-division-bar"></div>
        <div class="hero-controls">
          <button class="pill active" id="btn-sway" type="button">Showcase Sway: On</button>
          <button class="pill" id="btn-front" type="button">Front View</button>
          <button class="pill" id="btn-three-quarter" type="button">3/4 Depth View</button>
          <button class="pill" id="btn-side" type="button">Side Profile</button>
        </div>
        <span class="status-note">Drag the 3D pane to spin 360° · Scroll to zoom · Click any of the 27 cards below</span>
      </div>
    </section>

    <section>
      <div class="section-head">
        <div>
          <h2>0. Default / No Badge Frame (1 Model)</h2>
          <p>Slim hand-forged weathered pewter bezel with 4 flush iron rivets shown when a player has no badge equipped (or is unranked in a competitive format).</p>
        </div>
      </div>
      <div class="mythic-center" id="default-slot"></div>
    </section>

    <section>
      <div class="section-head">
        <div>
          <h2>1. Locked Ranked Ladder: Bronze, Silver &amp; Gold (12 Models · IV &rarr; III &rarr; II &rarr; I)</h2>
          <p>Left pane: locked concept photo. Right pane: real-time rendered Three.js 3D model.</p>
        </div>
      </div>
      <div id="bsg-matrix"></div>
    </section>

    <section>
      <div class="section-head">
        <div>
          <h2>2. Locked Ranked Ladder: Platinum, Diamond &amp; Mythic (9 Models)</h2>
          <p>Platinum emerald-silver blades, Diamond 16-prism crystal rings + calmed Diamond I crown, and Mythic Royal Phoenix Obsidian below.</p>
        </div>
      </div>
      <div id="pdm-matrix"></div>
      <div class="mythic-center" id="mythic-slot"></div>
    </section>

    <section>
      <div class="section-head">
        <div>
          <h2>3. Official Patreon Supporter Portrait Seals (5 Models)</h2>
          <p>Compact 6 o'clock official D2 coin medallions seated cleanly on the bottom rim so the circular portrait stays unobstructed.</p>
        </div>
      </div>
      <div class="grid-5" id="patreon-grid"></div>
    </section>
  </div>

  <script type="module" src="/client.js"></script>
</body>
</html>`;

Bun.serve({
  port: PORT,
  hostname: "127.0.0.1",
  async fetch(req) {
    const url = new URL(req.url);
    if (url.pathname === "/client.js") {
      return new Response(bundleJs, {
        headers: {
          "content-type": "application/javascript; charset=utf-8",
          "cache-control": "no-store",
        },
      });
    }
    if (url.pathname.startsWith("/meshy-glb/")) {
      const safeName = path.basename(url.pathname.slice("/meshy-glb/".length));
      if (!/^[a-z0-9-]+\.glb$/i.test(safeName)) {
        return new Response("Not Found", { status: 404 });
      }
      const file = Bun.file(path.join(MESHY_GLB_DIR, safeName));
      if (await file.exists()) {
        return new Response(file, {
          headers: {
            "content-type": "model/gltf-binary",
            "cache-control": "no-store",
          },
        });
      }
      return new Response("Not Found", { status: 404 });
    }
    if (url.pathname.startsWith("/meshy-2d/")) {
      const safeName = path.basename(url.pathname.slice("/meshy-2d/".length));
      if (!/^[a-z0-9-]+\.webp$/i.test(safeName)) {
        return new Response("Not Found", { status: 404 });
      }
      const file = Bun.file(path.join(MESHY_2D_DIR, safeName));
      if (await file.exists()) {
        return new Response(file, {
          headers: {
            "content-type": "image/webp",
            "cache-control": "no-store",
          },
        });
      }
      return new Response("Not Found", { status: 404 });
    }
    return new Response(HTML, {
      headers: {
        "content-type": "text/html; charset=utf-8",
        "cache-control": "no-store",
      },
    });
  },
});

console.log(`PREVIEW_RANK_SEALS_READY http://127.0.0.1:${PORT}`);
