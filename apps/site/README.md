# Spellwake landing page

This is the homepage for `spellwake.com`. The header download shortcut leads to the final section, where players can open `app.spellwake.com` in their browser. The desktop download control displays availability information until an installer is published.

Run the following from the repository root with Bun and FFmpeg on your path.

```sh
bun install --frozen-lockfile
bun run site:dev
```

Open http://127.0.0.1:6236/ for the local preview. Run the build again after edits and refresh. Use the `PORT` environment variable to change the port.

**Policy & Terms** opens the same dialog used in the app, starting on Community agreement. The reader, documents and styles live in `@spellwake/ui/policy`. Rebuild both clients after changes. The site loads `policy.js` on demand and the portable copy embeds it for offline reading. Opening the link in another tab uses the play app’s standalone `/agreement` page (local port 6204 for reviews).

## Inputs and output

- The build reads the runtime asset directory from `SPELLWAKE_RUNTIME_ASSETS`, defaulting to `~/.cache/sw-app-runtime`.
- The build embeds the application’s icons and logo animation and bundles Lora and Plus Jakarta Sans locally.
- Supply a browser-compatible MP4 as `apps/site/media/gameplay.mp4` or set `SITE_VIDEO` to its path. Choose a clear first frame. The particles sample it while the video is loading.
- `bun run site:build` writes the static website to `apps/site/dist/`. Serve it at the web root. It requires no application server or account configuration.
- `bun run site:portable` produces a self-contained `apps/site/review/Spellwake.html` for offline review. The review copy stays outside the web root.
- With `SPELLWAKE_RELEASE_ASSETS=true`, the build uses the prepared application and tabletop packages from `bun run release:assets`, applies the public web check, verifies individual asset hashes and requires an explicit `SITE_VIDEO` path.
- Both the source media and built output contain private assets. Keep them out of version control.

## Chapter artwork

The `chapterArt` entries in `chapter-art.ts` pair each background with its artist, portfolio and crop. The release fetch stages five WebPs per painting under `app/backgrounds/` at 1024, 1536, 2048, 3200 and 4096 pixels wide. The site build verifies their hashes and keeps them out of the playable client. The browser selects one size per painting for the current screen. The first painting loads once the video has a frame, and later chapters load one ahead. Direct navigation requests the destination immediately.

Local reviews read WebPs from `apps/site/media/backgrounds/` or the runtime cache. If a painting has no local WebPs, the original JPEG can still be used for review. The portable HTML embeds only the largest available size per painting. Missing local images or failed browser loads leave the Download background behind For everyone and Open source, and a white background behind Free forever. The artist credit appears only when its image loads.

The footer reads the artist from each rendered image’s `data-artist` attribute. When `data-artist-url` is present, the name links to the artist’s site in a new tab. An empty name hides the entire credit, including the brush.

## Motion

The WebGL 2 opening starts in darkness. The mark supplies paths for 30,000 moving strands. The strands bend slightly around the pointer. Each one releases two particles. Some trace the buttons and type as the rest gather into the opening frame. Scrolling burns through the playing video from the bottom up. The same glowing edge reveals the first illustration, title and card fan underneath. Scroll up to retrace the burn and restore the footage.

The video plays normally on hover. Press to burn through a patch of the moving picture. Holding the pointer still feeds the flame, and dragging leaves a continuous burning edge. The opening reveals the page background. Each patch cools and reforms over about two seconds. Touch scrolling remains available.

With WebGL 2 enabled, the same canvas presents both the burn and the intact picture. At the top, it draws only new video frames and skips the burn and particle passes. Reduced motion and the non-WebGL fallback use the native video layer.

The chapter tabs, Download shortcut, navigation drawer and arrow keys go straight to the selected scene. Manual scrolling plays the full transitions. The Spellwake tab and Back to top go to gameplay. The top-left mark replays the opening.

During the opening and on Download, the gold strands bend gently at a distance and part more strongly near the pointer. Click or tap for a small burst. The faster you click, the farther the strands scatter. A short pause resets the effect. Hold or drag over the mark to keep sending small bursts through the strands. The opening releases the strands on schedule, even if the pointer is still down. A fresh press starts a burn on the video.

Press Escape to skip the opening, or use Tab to focus the skip control. With focus on the page, Space pauses or resumes playback. Opening the navigation drawer pauses playback and sound until the drawer closes. Escape closes it and returns focus to the menu button.

The first visit is silent. The speaker button saves a local preference for the landing page. Later visits start the ambient soundtrack only if the visitor opted in and the browser allows it. If autoplay is blocked, use the speaker button to start sound. The gameplay video stays muted.

Hover or keyboard-focus the home mark to play the app’s ribbon animation. The footer fades between chapter labels, artwork credits, arrow directions, and sound states.

Browsers without WebGL 2 bypass the opening. The system reduced-motion preference also skips the opening, starts the video paused, and disables the drawer, logo and footer animations.

## Verification

With workspace dependencies and Playwright Chromium installed, run

```sh
bun run site:verify
```

The offline checks cover particle counts, hover, click, tap, burn transparency, drag recovery, reversible scrolling, playback, chapter navigation, layout, and replay, including a touch viewport, reduced motion, and a missing WebGL 2 context. They sample the rendered picture after a burn heals and after scrolling all the way back from the download section. For a visual check, move the pointer through the forming mark, let the first frame resolve, then scroll slowly into the card fan and back up.
