# Spellwake landing page

Run these commands from the repository root with Bun and FFmpeg on your path.

```sh
bun apps/site/build.mjs --serve
```

Open http://127.0.0.1:6236/ for the local preview. Run the build again after edits and refresh. Use the `PORT` environment variable to change the port.

## Inputs and output

- The build reads the runtime asset directory from `SPELLWAKE_RUNTIME_ASSETS`, defaulting to `~/.cache/sw-app-runtime`.
- Supply a browser-compatible MP4 as `apps/site/media/gameplay.mp4` or set `SITE_VIDEO` to its path. Choose a clear first frame. The shards sample it while the video is loading.
- `bun apps/site/build.mjs` writes a static site to `apps/site/dist/`. Add `--portable` to produce a self-contained `dist/Spellwake.html` for offline review.
- Both the source media and built output contain private assets. Keep them out of version control.

## Motion

The WebGL 2 opening starts in darkness. The mark supplies paths for 30,000 moving strands. Each strand splits into two triangles, with a subset tracing measured button and text positions before the film settles. Moving over the playing video sketches its current contours near the pointer. The first scroll scatters the same 60,000 triangles and scrolling up reverses the motion.

Press Escape to skip the opening, or use Tab to focus the skip control. Reduced motion and browsers without WebGL 2 bypass the opening.

## Verification

With workspace dependencies and Playwright Chromium installed, run

```sh
node node_modules/typescript/bin/tsc -p apps/site
bun apps/site/build.mjs --portable
node apps/site/verify.mjs
```

The offline checks cover playback, chapter navigation, layout, and replay, including a touch viewport, reduced motion, and a missing WebGL 2 context. For a visual check, move the pointer through the forming mark, let the first frame resolve, then scroll slowly into the card fan and back up.
