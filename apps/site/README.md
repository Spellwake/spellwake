# Spellwake landing page

This is the homepage for `spellwake.com`. Download in the header, drawer or footer goes to the final section and opens the platform chooser. Scrolling and the chapter markers let visitors reach the section without opening the chooser. Open in browser goes straight to `app.spellwake.com`.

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
- `bun run site:portable` produces `apps/site/review/Spellwake.html` for offline review. The review copy stays outside the web root. The card faces and rank portraits require a connection.
- With `SPELLWAKE_RELEASE_ASSETS=true`, the build uses the prepared application and tabletop packages from `bun run release:assets`, applies the public web check, verifies individual asset hashes and requires an explicit `SITE_VIDEO` path.
- Both the source media and built output contain private assets. Keep them out of version control.

## Downloads

The Download dialog puts the detected platform first and expands it each time the dialog opens. Opening another platform collapses the previous one. Use the up and down arrow keys to move between platforms and Enter or Space to toggle details. The first phone step opens the lightweight `/install/` guide in a new tab on the playable app’s origin. Its Home Screen icon launches the app at `/`.

Each desktop build has its own download row. On Macs, the browser’s architecture hint highlights the matching installer. Without a hint, both chips get equal emphasis. On Linux the chooser highlights AppImage unless the browser identifies Debian or Ubuntu.

Build the playable client with `bun run web:build` and run `bun run web:qualify` to check both mobile install flows, offline recovery and the generated search and sharing tags. Set `SITE_PREVIEW_PLAY_PORT` to the local web preview port when running `site:dev` to try the install handoff locally. The published links stay unchanged.

Production builds after 1.0.0 use the app version and the same installer URLs as the release publisher. The publisher checks all seven downloads, including both Mac appearances for each chip.

For a local preview or the original 1.0.0 release, run `bun apps/play/scripts/desktop-installers.ts --links <tag> <artifact-directory>` from the repository root after publication. Supply the directory containing the four original `spellwake-<platform>` artifacts from the release run. The command downloads the public release assets without credentials, checks their sizes and SHA-256 hashes against the tested files, and prints a JSON object for `SITE_INSTALLERS`. It rejects draft releases and mismatched files.

Set `SITE_INSTALLERS` to the verified JSON and rebuild the site. Only configured links appear. Omit the variable for browser-only builds. Platforms without installers show an availability message. The browser link stays on the final section.

| Key | Package |
| --- | --- |
| `windowsX64` | Windows x64 installer (.exe) |
| `macArm64` | Apple silicon Mac (.dmg) |
| `macArm64Dark` | Apple silicon Mac with dark Finder artwork (-dark.dmg) |
| `macX64` | Intel Mac (.dmg) |
| `macX64Dark` | Intel Mac with dark Finder artwork (-dark.dmg) |
| `appImage` | Linux x64 (.AppImage) |
| `deb` | Debian or Ubuntu x64 (.deb) |

The Mac links follow the browser’s light or dark preference until download. Each disk image has a fixed background and contains the same signed app as its matching variant. If a release has no dark images, both links keep their original URLs.

## Chapter artwork

The `chapterArt` entries in `chapter-art.ts` pair each background with its artist, portfolio and crop. The release fetch stages five WebPs per painting under `app/backgrounds/` at 1024, 1536, 2048, 3200 and 4096 pixels wide. The site build verifies their hashes and keeps them out of the playable client. The browser selects one size per painting for the current screen. Once the video has a frame, the page fetches and decodes the three paintings in order during the opening. Direct navigation requests the destination immediately.

Local reviews read WebPs from `apps/site/media/backgrounds/` or the runtime cache. The portable HTML embeds only the largest available size per painting. Missing local images or failed browser loads leave the Download background behind For everyone and Open source, and a white background behind Free forever. The artist credit appears only when its image loads.

After the opening starts, the page loads the shared 3D studio, rank models, wear and foil maps, and ten images directly from Scryfall. An early jump to Download defers these requests until the visitor returns to the other chapters. The studio compiles shaders and uploads textures offscreen as they arrive. WebGL 2 is required for the hand, deck and seals. Without it, the chapter copy, background paintings and navigation still work.

The seven entries in `hand-cards.ts` specify printing IDs, set codes, finishes and conditions, starting with the top card. Keep the set code paired with its printing so the app selects the correct foil frame. The hand and 60-card library share the app’s Obsidian Charcoal Matte sleeve. The hand uses the tabletop’s card stock, pressed seams and foil shader with the card inspector’s lighting. Click or tap a card in For everyone to inspect the same sleeved print up close. Moving the pointer tilts the card, keeping the foil and paper wear visible. Drag or hold to pick up a card at the same enlarged size. The card leans into each change of direction, settles when you stop and slides back into its slot on release. Press Escape to cancel a drag or close inspection. Missing scans leave those cards out of both the hand and deck.

The Open source seals use Scryfall art crops. Each entry in `rank-portraits.ts` pairs a seal with an exact printing, its artist, the artist’s website and a crop position. Keep these together when changing a portrait. A missing model leaves that slot empty. A missing crop leaves the model's aperture blank and hides its artist link.

The footer reads the artist from each rendered image’s `data-artist` attribute. When `data-artist-url` is present, the name links to the artist’s site in a new tab. An empty name hides the entire credit, including the brush.

## Motion

The WebGL 2 opening starts in darkness. The mark supplies paths for 30,000 moving strands. The strands bend slightly around the pointer. Each one releases two sparks. Some trace the live buttons and type. The others follow the burst toward nearby contours sampled from the visible crop of the poster. They turn along those edges as the full-resolution video fills in. Scrolling burns through the playing video from the bottom up. The same glowing edge reveals the first illustration, title and card fan underneath. Scroll up to retrace the burn and restore the footage.

The video plays normally on hover. Press to burn through a patch of the moving picture. Holding the pointer still feeds the flame, and dragging leaves a continuous burning edge. The opening reveals the page background. Each patch cools and reforms over about two seconds. Touch scrolling remains available.

With WebGL 2 enabled, the same canvas presents both the burn and the intact picture. At the top, it draws only new video frames and skips the burn and particle passes. Reduced motion and the non-WebGL fallback use the native video layer.

The chapter tabs, Download shortcut, navigation drawer and arrow keys go straight to the selected scene. Manual scrolling plays the full transitions. The Spellwake tab and Back to top go to gameplay. The top-left mark replays the opening.

During the opening and on Download, the gold strands bend gently at a distance and part more strongly near the pointer. Click or tap for a small burst. The faster you click, the farther the strands scatter. A short pause resets the effect. Hold or drag over the mark to keep sending small bursts through the strands. The opening releases the strands on schedule, even if the pointer is still down. A fresh press starts a burn on the video.

The header and footer appear together as the particles form the gameplay video. Press Escape to skip the opening, or use Tab to focus the skip control. With focus on the page, Space pauses or resumes playback. Opening the navigation drawer pauses playback and sound until the drawer closes. Escape closes it and returns focus to the menu button.

The first visit is silent. The speaker button saves a local preference for the landing page, separate from the game's volume settings. Later visits play The Sleeping Kingdom only if the visitor opted in and the browser allows playback. If autoplay is blocked, use the speaker button to start sound. The gameplay video stays muted. The static page requests the menu MP3 only when sound is enabled. The portable copy embeds it for offline playback.

Hover or keyboard-focus the home mark to load and play the app’s ribbon animation. The portable build embeds the animation for offline use. The footer fades between chapter labels, artwork credits, arrow directions, and sound states.

Browsers without WebGL 2 bypass the opening. The system reduced-motion preference also skips the opening, starts the video paused, and disables the drawer, logo and footer animations.

## Verification

With workspace dependencies and Playwright Chromium installed, run

```sh
bun run site:verify
```

The offline checks cover particle counts, hover, click, tap, burn transparency, drag recovery, reversible scrolling, playback, chapter navigation, layout, and replay, including a touch viewport, reduced motion, and a missing WebGL 2 context. They sample the rendered picture after a burn heals and after scrolling all the way back from the download section. For a visual check, move the pointer through the forming mark, let the first frame resolve, then scroll slowly into the card fan and back up.
