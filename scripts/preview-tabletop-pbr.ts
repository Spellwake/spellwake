#!/usr/bin/env bun
/**
 * Dedicated interactive 3D Before vs. After Studio for the @spellwake/game-scene
 * procedural tabletop micro-detail PBR upgrades (matte TCG sleeve grain, 60-card
 * library stack edges and stippled beveled neoprene playmat rubber).
 *
 * Run: bun run scripts/preview-tabletop-pbr.ts
 */

import { homedir } from "node:os";
import { join } from "node:path";
import { sleeveFilmPaths } from "../benchmarks/browser-rendering/src/sleeve-film";

const PORT = Number(process.env.PORT || 4195);

const buildResult = await Bun.build({
  entrypoints: ["scripts/preview-tabletop-pbr-client.ts"],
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
  <title>Spellwake Tabletop PBR Micro-Detail Studio · Before vs. After</title>
  <style>
    :root {
      --bg: #080b11;
      --panel: #111622;
      --border: rgba(255, 255, 255, 0.09);
      --gold: #e8ba4a;
      --teal: #5ce6d6;
      --text: #eef2f9;
      --muted: #98a6bd;
    }
    * { box-sizing: border-box; }
    html, body {
      margin: 0;
      height: 100%;
      background: var(--bg);
      color: var(--text);
      font-family: Inter, ui-sans-serif, system-ui, -apple-system, Segoe UI, Roboto, sans-serif;
      overflow: hidden;
    }
    .shell {
      display: grid;
      grid-template-rows: auto 1fr auto;
      height: 100vh;
    }
    header {
      display: flex;
      justify-content: space-between;
      align-items: center;
      gap: 16px;
      flex-wrap: wrap;
      padding: 12px 20px;
      background: rgba(17, 22, 34, 0.92);
      border-bottom: 1px solid var(--border);
    }
    .title-block h1 {
      margin: 0;
      font-size: 16px;
      font-weight: 700;
      letter-spacing: -0.01em;
    }
    .title-block p {
      margin: 3px 0 0;
      font-size: 12px;
      color: var(--muted);
    }
    .controls {
      display: flex;
      align-items: center;
      gap: 8px;
      flex-wrap: wrap;
    }
    .btn-group {
      display: inline-flex;
      background: rgba(8, 11, 17, 0.75);
      border: 1px solid var(--border);
      border-radius: 8px;
      padding: 3px;
      gap: 3px;
    }
    button {
      appearance: none;
      border: none;
      background: transparent;
      color: var(--muted);
      font-size: 12px;
      font-weight: 600;
      padding: 6px 11px;
      border-radius: 6px;
      cursor: pointer;
      transition: background 120ms ease, color 120ms ease;
    }
    button:hover {
      color: var(--text);
      background: rgba(255, 255, 255, 0.06);
    }
    button.active {
      background: rgba(232, 186, 74, 0.18);
      color: var(--gold);
    }
    .stage-wrap {
      position: relative;
      width: 100%;
      height: 100%;
      overflow: hidden;
    }
    #stage-canvas {
      width: 100%;
      height: 100%;
      display: block;
    }
    .side-badges {
      position: absolute;
      top: 14px;
      left: 18px;
      right: 18px;
      display: flex;
      justify-content: space-between;
      pointer-events: none;
      z-index: 2;
    }
    .side-badge {
      padding: 6px 12px;
      border-radius: 999px;
      font-size: 11px;
      font-weight: 700;
      letter-spacing: 0.06em;
      backdrop-filter: blur(8px);
    }
    .side-badge.flat {
      background: rgba(17, 22, 34, 0.84);
      border: 1px solid rgba(255, 255, 255, 0.16);
      color: #c2ccdd;
    }
    .side-badge.upgraded {
      background: rgba(18, 42, 42, 0.86);
      border: 1px solid rgba(92, 230, 214, 0.45);
      color: var(--teal);
    }
    footer {
      display: flex;
      justify-content: space-between;
      align-items: center;
      gap: 14px;
      flex-wrap: wrap;
      padding: 10px 20px;
      background: rgba(17, 22, 34, 0.94);
      border-top: 1px solid var(--border);
      font-size: 12px;
      color: var(--muted);
    }
    .light-bar {
      display: flex;
      align-items: center;
      gap: 10px;
    }
    input[type="range"] {
      width: 140px;
      accent-color: var(--gold);
    }
    .metric-pill {
      padding: 4px 10px;
      border-radius: 6px;
      background: rgba(92, 230, 214, 0.1);
      border: 1px solid rgba(92, 230, 214, 0.28);
      color: var(--teal);
      font-weight: 600;
      font-size: 11px;
    }
  </style>
</head>
<body>
  <div class="shell">
    <header>
      <div class="title-block">
        <h1>Tabletop Micro-Detail PBR Studio (Before vs. After)</h1>
        <p>Live 3D inspection of packages/game-scene/src/micro-detail-maps.ts. Drag to orbit, scroll to zoom.</p>
      </div>
      <div class="controls">
        <div class="btn-group" aria-label="Camera Presets">
          <button data-preset="overview" class="active">Full Split</button>
          <button data-preset="sleeve">Matte Sleeve</button>
          <button data-preset="deck">60-Card Stack</button>
          <button data-preset="playmat">Playmat Edge</button>
        </div>
        <div class="btn-group" aria-label="Compare Mode">
          <button data-mode="split" class="active">Split A/B</button>
          <button data-mode="upgraded">All Upgraded</button>
          <button data-mode="original">All Flat</button>
        </div>
      </div>
    </header>

    <div class="stage-wrap">
      <div class="side-badges">
        <span id="left-tag" class="side-badge flat">LEFT: ORIGINAL FLAT</span>
        <span id="right-tag" class="side-badge upgraded">RIGHT: UPGRADED MICRO-DETAIL PBR</span>
      </div>
      <canvas id="stage-canvas"></canvas>
    </div>

    <footer>
      <div id="scene-note">Left side = Original Flat materials. Right side = Upgraded Micro-Detail PBR.</div>
      <div class="light-bar">
        <button id="auto-sweep-btn" class="active">Auto-Sweep Light: ON</button>
        <label for="light-sweep">Lamp Angle</label>
        <input id="light-sweep" type="range" min="0" max="100" value="0" />
        <span class="metric-pill">Procedural Gen: <span id="gen-time">...</span> · 0 KB Network</span>
      </div>
    </footer>
  </div>

  <script type="module" src="/app.js"></script>
</body>
</html>
`;

const server = Bun.serve({
  port: PORT,
  fetch(req) {
    const url = new URL(req.url);
    for (const path of sleeveFilmPaths("matte")) {
      if (url.pathname === "/" + path) {
        const cache = process.env.SPELLWAKE_DEV_RUNTIME_ASSETS_DIR || join(homedir(), ".cache/sw-app-runtime");
        return new Response(Bun.file(join(cache, path)));
      }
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

console.log(`Tabletop PBR Micro-Detail Studio ready at http://localhost:${server.port}/`);
