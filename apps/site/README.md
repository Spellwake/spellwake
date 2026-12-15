# Spellwake landing page

Run these commands from the repository root with Bun and FFmpeg on your path.

```sh
bun apps/site/build.mjs --serve
```

Open http://127.0.0.1:6236/ for the local preview. Run the build again after edits and refresh. Use the `PORT` environment variable to change the port.

## Inputs and output

- The build reads the runtime asset directory from `SPELLWAKE_RUNTIME_ASSETS`, defaulting to `~/.cache/sw-app-runtime`.
- Supply a browser-compatible MP4 as `apps/site/media/gameplay.mp4` or set `SITE_VIDEO` to its path. The opening uses the contours of the first frame, so choose a clear frame without a fade from black.
- `bun apps/site/build.mjs` writes a static site to `apps/site/dist/`. Add `--portable` to produce a self-contained `dist/Spellwake.html` for offline review.
- Both the source media and built output contain private assets. Keep them out of version control.

## Verification

With workspace dependencies and Playwright Chromium installed, run

```sh
node node_modules/typescript/bin/tsc -p apps/site
bun apps/site/build.mjs --portable
node apps/site/verify.mjs
```

The offline checks cover playback, chapter navigation, layout, and replay, including a touch viewport, reduced motion, and a missing WebGL 2 context. For a visual check, move the pointer through the forming mark, let the first frame resolve, then scroll slowly into the card fan and back up.
