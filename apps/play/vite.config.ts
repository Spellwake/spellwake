import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { homedir } from "node:os";
import { dirname, extname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import runtimeHashes from "./runtime-hashes.json" with { type: "json" };
import { devMatchRooms } from "./scripts/dev-match-rooms.ts";
import {
  crawlFiles,
  DESCRIPTION,
  metadata,
  pageMetadata,
  PLAY,
  PUBLIC_PLAY_ROUTES,
} from "./scripts/product-copy.ts";
import { installSteps } from "./scripts/mobile-install.ts";
import { webWorker } from "./scripts/web-worker.ts";
import { defineConfig, type Plugin } from "vite";
import { designPixels } from "./scripts/design-pixels.ts";
import { checkRuntimeAsset } from "./scripts/check-runtime-asset.ts";
import { parseCardIcons } from "@spellwake/card-renderer/card-icons";
import react from "@vitejs/plugin-react";
import { vanillaExtractPlugin } from "@vanilla-extract/vite-plugin";

const mainEntry = fileURLToPath(new URL("./index.html", import.meta.url));
const installEntry = fileURLToPath(new URL("./install/index.html", import.meta.url));
const repoRoot = fileURLToPath(new URL("../..", import.meta.url));
const nodeRequire = createRequire(import.meta.url);

const release = process.env.SPELLWAKE_RELEASE_ASSETS === "true";
const appRuntimeDir = release
  ? resolve(repoRoot, ".release-assets/app")
  : process.env.SPELLWAKE_DEV_RUNTIME_ASSETS_DIR?.trim() ||
    join(homedir(), ".cache", "sw-app-runtime");

// Texture painters run synchronously. Feed them the two ribbons and their
// highlights from the same private SVG that ships with this build.
function emblemPaths(): string[] | null {
  const file = join(appRuntimeDir, "logo.svg");
  // Source-only development and browser tests run without private artwork.
  if (!release && !existsSync(file)) return null;
  const svg = readFileSync(file, "utf8");
  const paths = Array.from(
    svg.matchAll(/<path\s[^>]*?fill-opacity="([^"]+)"[^>]*?\sd="([^"]+)"/g),
  );
  if (
    !svg.includes('viewBox="0 0 60 70"') ||
    paths.map((p) => p[1]).join() !== "1,0.55,1,0.55"
  ) {
    throw new Error("Expected two Spellwake ribbons with highlights in logo.svg");
  }
  return paths.map((p) => p[2]!.trim());
}

// Keep the two private die engravings out of the application source. Only
// pass path data to the canvas painter, never an SVG document or markup.
function planarMarks() {
  return ["PW", "CHAOS"].map(id => {
    const path = `dice/planar/${id}.svg`;
    const file = join(appRuntimeDir, path);
    if (!existsSync(file)) return null;
    if (release) checkRuntimeAsset(file, path);
    const svg = readFileSync(file, "utf8");
    const box = /viewBox=["']0 0 (\d+) (\d+)["']/.exec(svg);
    const d = /<path\s[^>]*?\bd=["']([^"']+)["']/.exec(svg)?.[1];
    if (!box || !d || !Number(box[1]) || !Number(box[2])) throw new Error(`Invalid planar mark: ${id}`);
    return { width: Number(box[1]), height: Number(box[2]), d };
  });
}

const planarLightPath = "dice/planar/eternities.bin";

// Keep the optional volume out of the JS bundle. Only a Planechase
// match requests it, and a source-only checkout uses procedural light.
function planarLightPlugin(mode: string): Plugin {
  const file = join(appRuntimeDir, planarLightPath);
  const enabled = existsSync(file);
  if (enabled && release) checkRuntimeAsset(file, planarLightPath);
  const url = (mode === "subpath" ? "/play/" : "/") + planarLightPath;
  return {
    name: "spellwake-planar-light",
    config: () => ({ define: { __SPELLWAKE_PLANAR_LIGHT__: JSON.stringify(enabled ? url : null) } }),
    generateBundle() {
      if (enabled) this.emitFile({ type: "asset", fileName: planarLightPath, source: readFileSync(file) });
    },
  };
}

function cardIcons() {
  const file = join(appRuntimeDir, "card-icons.json");
  if (!release && !existsSync(file)) return null;
  checkRuntimeAsset(file, "card-icons.json");
  return parseCardIcons(JSON.parse(readFileSync(file, "utf8")));
}

function resolveThreeDracoDir(): string {
  const candidates = [
    resolve(repoRoot, "packages/game-scene/node_modules/three/examples/jsm/libs/draco/gltf"),
    resolve(repoRoot, "apps/play/node_modules/three/examples/jsm/libs/draco/gltf"),
    resolve(repoRoot, "node_modules/three/examples/jsm/libs/draco/gltf"),
  ];
  try {
    const threePkg = nodeRequire.resolve("three/package.json");
    candidates.unshift(resolve(dirname(threePkg), "examples/jsm/libs/draco/gltf"));
  } catch {
    // Fall through to workspace candidates.
  }
  return candidates.find((dir) => existsSync(join(dir, "draco_wasm_wrapper.js"))) ?? candidates[0]!;
}

const MIME_BY_EXT: Record<string, string> = {
  ".json": "application/json; charset=utf-8",
  ".glb": "model/gltf-binary",
  ".hdr": "application/octet-stream",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".jpeg": "image/jpeg",
  ".webp": "image/webp",
  ".svg": "image/svg+xml; charset=utf-8",
  ".woff2": "font/woff2",
  ".ttf": "font/ttf",
  ".js": "application/javascript; charset=utf-8",
  ".wasm": "application/wasm",
};

/** Local match overrides use the same room pack as production. */
function localSceneRoomsDevPlugin(): Plugin {
  return {
    name: "spellwake-local-scene-rooms-dev",
    apply: "serve",
    configureServer(server) {
      const dracoDir = resolveThreeDracoDir();
      // Release checks run a Vite server without a developer's private cache.
      const roomsDir = release
        ? resolve(repoRoot, ".release-assets/tabletop/rooms")
        : process.env.SPELLWAKE_LOCAL_ROOMS_DIR?.trim() || join(appRuntimeDir, "rooms");
      const devRefsDir = process.env.SPELLWAKE_DEV_REFS_DIR?.trim() ||
        join(homedir(), ".cache", "sw-ui-refs");
      const matchRooms = devMatchRooms(
        join(server.config.cacheDir, "match-rooms"),
        () => server.ws.send({ type: "custom", event: "spellwake:room-change", data: null }),
      );
      server.middlewares.use("/__rooms", (req, res, next) => {
        const rawUrl = (req.url ?? "/").split("?")[0] ?? "/";
        const cleanPath = rawUrl.replace(/^\/+/, "");

        if (cleanPath === "catalog.json") {
          res.setHeader("Content-Type", "application/json; charset=utf-8");
          res.setHeader("Cache-Control", "no-store");
          const catalog = join(roomsDir, "catalog.json");
          if (!existsSync(catalog)) {
            res.statusCode = 404;
            res.end();
            return;
          }
          matchRooms(req, res, JSON.parse(readFileSync(catalog, "utf8")));
          return;
        }
        const serveSafeFile = (baseDir: string, rel: string): boolean => {
          const full = resolve(baseDir, rel);
          if (!full.startsWith(resolve(baseDir) + sep)) return false;
          if (!existsSync(full) || !statSync(full).isFile()) return false;
          const mime =
            MIME_BY_EXT[extname(full).toLowerCase()] ??
            "application/octet-stream";
          res.setHeader("Content-Type", mime);
          // Allow browser preload cache for static room geometry/textures while
          // keeping catalog.json uncached above for live room switching.
          res.setHeader(
            "Cache-Control",
            extname(full).toLowerCase() === ".json"
              ? "no-store"
              : "public, max-age=3600",
          );
          res.end(readFileSync(full));
          return true;
        };

        if (cleanPath.startsWith("draco/")) {
          if (serveSafeFile(dracoDir, cleanPath.slice("draco/".length))) return;
        }

        if (!serveSafeFile(roomsDir, cleanPath)) next();
      });

      server.middlewares.use("/__dev-refs", (req, res, next) => {
        if (!existsSync(devRefsDir)) return next();
        const rawUrl = (req.url ?? "/").split("?")[0] ?? "/";
        const cleanPath = rawUrl.replace(/^\/+/, "");
        if (!cleanPath) return next();
        const full = resolve(devRefsDir, cleanPath);
        if (!full.startsWith(resolve(devRefsDir) + sep)) return next();
        if (!existsSync(full) || !statSync(full).isFile()) return next();
        const mime =
          MIME_BY_EXT[extname(full).toLowerCase()] ??
          "application/octet-stream";
        res.setHeader("Content-Type", mime);
        res.setHeader("Cache-Control", "no-cache");
        res.end(readFileSync(full));
      });

      // Only serve allowlisted files from the selected runtime package.
      server.middlewares.use((req, res, next) => {
        if (!existsSync(appRuntimeDir)) return next();
        const rawUrl = (req.url ?? "/").split("?")[0] ?? "/";
        const stripped = rawUrl.replace(/^\/play\//, "/").replace(/^\/+/, "");
        if (stripped !== planarLightPath && !Object.hasOwn(runtimeHashes, stripped) && !/^(?:card-frames|fonts\/cards|builder-preview)\//.test(stripped)) {
          return next();
        }
        const full = resolve(appRuntimeDir, stripped);
        if (!full.startsWith(resolve(appRuntimeDir) + sep)) return next();
        if (!existsSync(full) || !statSync(full).isFile()) return next();
        const mime =
          MIME_BY_EXT[extname(full).toLowerCase()] ??
          "application/octet-stream";
        res.setHeader("Content-Type", mime);
        res.setHeader("Cache-Control", "no-cache");
        res.end(readFileSync(full));
      });
    },
  };
}

const SITE_WEBMANIFEST = JSON.stringify(
  {
    id: "/",
    name: "Spellwake",
    short_name: "Spellwake",
    description: DESCRIPTION,
    start_url: "/",
    scope: "/",
    lang: "en",
    categories: ["games"],
    display: "standalone",
    background_color: "#070d14",
    theme_color: "#070d14",
    shortcuts: [
      { name: "Open Play", url: "/open-play/decks" },
      { name: "Collection Play", url: "/collection/decks" },
    ],
    icons: [
      {
        src: "/icon-192.png",
        sizes: "192x192",
        type: "image/png",
        purpose: "any maskable",
      },
      {
        src: "/icon-512.png",
        sizes: "512x512",
        type: "image/png",
        purpose: "any maskable",
      },
      {
        src: "/logo.svg",
        sizes: "any",
        type: "image/svg+xml",
        purpose: "any",
      },
    ],
  },
  null,
  2,
);

const webFiles = {
  "site.webmanifest": SITE_WEBMANIFEST,
  ...crawlFiles(PLAY),
};

/**
 * Serves and emits static web metadata files (`site.webmanifest` and
 * `robots.txt`) that contain no private artwork and must always ship in web
 * builds even when `apps/play/public/` is regenerated by `prepare-assets.ts`.
 */
function webSeoStaticPlugin(mode: string): Plugin {
  return {
    name: "spellwake-web-seo-static",
    transformIndexHtml(html, context) {
      return html
        .replace("<!-- METADATA -->", () => metadata(PLAY, context.path === "/install/index.html"))
        .replace("<!-- IPHONE -->", () => installSteps("iphone", true))
        .replace("<!-- ANDROID -->", () => installSteps("android", true));
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const clean = (req.url ?? "/").split("?")[0] ?? "/";
        if (clean === "/site.webmanifest" || clean === "/play/site.webmanifest") {
          res.setHeader("Content-Type", "application/manifest+json; charset=utf-8");
          res.end(SITE_WEBMANIFEST);
          return;
        }
        if (clean === "/robots.txt" || clean === "/play/robots.txt") {
          res.setHeader("Content-Type", "text/plain; charset=utf-8");
          res.end(webFiles["robots.txt"]);
          return;
        }
        if (clean === "/sitemap.xml" || clean === "/play/sitemap.xml") {
          res.setHeader("Content-Type", "application/xml; charset=utf-8");
          res.end(webFiles["sitemap.xml"]);
          return;
        }
        next();
      });
    },
    generateBundle() {
      for (const [fileName, source] of Object.entries(webFiles)) {
        this.emitFile({ type: "asset", fileName, source });
      }
    },
    writeBundle(options) {
      if (mode === "tauri" || mode === "subpath" || !options.dir) return;
      const rootHtmlPath = join(options.dir, "index.html");
      if (!existsSync(rootHtmlPath)) return;
      const rootHtml = readFileSync(rootHtmlPath, "utf8");
      const rootMeta = metadata(PLAY, false);
      if (!rootHtml.includes(rootMeta)) {
        throw new Error("Expected root metadata block in built index.html for public route SEO emission.");
      }
      for (const route of PUBLIC_PLAY_ROUTES) {
        const routeDir = join(options.dir, route.slug);
        mkdirSync(routeDir, { recursive: true });
        writeFileSync(
          join(routeDir, "index.html"),
          rootHtml.replace(rootMeta, () => pageMetadata(PLAY, route)),
          "utf8",
        );
      }
    },
  };
}

export default defineConfig(({ mode, isPreview }) => ({
  define: isPreview ? {} : {
    __SPELLWAKE_PATHS__: JSON.stringify(emblemPaths()),
    __SPELLWAKE_PLANAR_MARKS__: JSON.stringify(planarMarks()),
    __SPELLWAKE_CARD_ICONS__: JSON.stringify(cardIcons()),
    // The optional local frame pack is not in the published asset inventory.
    __SPELLWAKE_CARD_FRAMES__: existsSync(join(appRuntimeDir, "card-frames", "manifest.json")),
    // The card compositor typefaces are local study inputs only.
    __SPELLWAKE_LOCAL_PRINT_FONTS__: process.env.SPELLWAKE_RELEASE_ASSETS !== "true" &&
      ["beleren-sc", "beleren-bold", "mplantin-italic", "gotham-medium"].every((file) =>
        existsSync(join(repoRoot, "apps/play/public/fonts/cards", file + ".woff2")),
      ),
  },
  plugins: [
    react(),
    vanillaExtractPlugin(),
    planarLightPlugin(mode),
    localSceneRoomsDevPlugin(),
    webSeoStaticPlugin(mode),
    mode !== "tauri" && mode !== "subpath" && webWorker(),
  ],
  base: mode === "subpath" ? "/play/" : "/",
  clearScreen: false,
  css: { postcss: { plugins: [designPixels()] } },
  build: {
    outDir: mode === "tauri" ? "dist-tauri" : "dist",
    rollupOptions: {
      input: {
        app: mainEntry,
        ...(mode !== "tauri" && mode !== "subpath" && { install: installEntry }),
      },
    },
  },
  server: {
    host: process.env.TAURI_DEV_HOST || "127.0.0.1",
    port: 6204,
    strictPort: true,
    ...(process.env.TAURI_DEV_HOST
      ? {
          hmr: { protocol: "ws", host: process.env.TAURI_DEV_HOST, port: 6205 },
        }
      : {}),
    watch: { ignored: ["**/src-tauri/**", "**/dist/**", "**/dist-tauri/**"] },
  },
}));
