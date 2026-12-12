import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { createRequire } from "node:module";
import { homedir } from "node:os";
import { dirname, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { devMatchRooms } from "./scripts/dev-match-rooms";
import { defineConfig, loadEnv, type Plugin } from "vite";
import { designPixels } from "./scripts/design-pixels";
import react from "@vitejs/plugin-react";
import { vanillaExtractPlugin } from "@vanilla-extract/vite-plugin";

const mainEntry = fileURLToPath(new URL("./index.html", import.meta.url));
const repoRoot = fileURLToPath(new URL("../..", import.meta.url));
const nodeRequire = createRequire(import.meta.url);

const devAppRuntimeDir =
  process.env.SPELLWAKE_DEV_RUNTIME_ASSETS_DIR?.trim() ||
  join(homedir(), ".cache", "sw-app-runtime");

// Texture painters run synchronously. Feed them the two ribbons and their
// highlights from the same private SVG that ships with this build.
function emblemPaths(): string[] | null {
  const release = process.env.SPELLWAKE_RELEASE_ASSETS === "true";
  const dir = release ? resolve(repoRoot, ".release-assets/app") : devAppRuntimeDir;
  const file = join(dir, "logo.svg");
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

/**
 * Dev-only middleware serving external local 3D room bundles (never bundled into Git or prod).
 * Looks for baked room folders in `SPELLWAKE_LOCAL_ROOMS_DIR` or the local dev cache.
 */
function localSceneRoomsDevPlugin(): Plugin {
  return {
    name: "spellwake-local-scene-rooms-dev",
    apply: "serve",
    configureServer(server) {
      const dracoDir = resolveThreeDracoDir();
      const envRoomsDir = process.env.SPELLWAKE_LOCAL_ROOMS_DIR?.trim();
      const cozyCacheDir = join(homedir(), ".cache", "sw-bl", "cozy_baked");
      const localTexturesDir = process.env.SPELLWAKE_LOCAL_TEXTURES_DIR?.trim();
      const devRefsDir =
        process.env.SPELLWAKE_DEV_REFS_DIR?.trim() ||
        join(homedir(), ".cache", "sw-ui-refs");

      const roomDirs = new Map<string, { name: string; dir: string }>();
      let externalCatalogFile: string | null = null;
      if (envRoomsDir && existsSync(envRoomsDir)) {
        const rootCatalog = join(envRoomsDir, "catalog.json");
        if (existsSync(rootCatalog) && statSync(rootCatalog).isFile()) {
          externalCatalogFile = rootCatalog;
        }
        const manifestFile = join(envRoomsDir, "manifest.json");
        if (existsSync(manifestFile)) {
          roomDirs.set("local-room", { name: "Local Room", dir: envRoomsDir });
        } else {
          for (const entry of readdirSync(envRoomsDir, { withFileTypes: true })) {
            if (!entry.isDirectory()) continue;
            const subDir = join(envRoomsDir, entry.name);
            const subManifest = join(subDir, "manifest.json");
            if (!existsSync(subManifest)) continue;
            let roomName = entry.name
              .split(/[-_]+/)
              .filter(Boolean)
              .map((part) => part[0]!.toUpperCase() + part.slice(1))
              .join(" ");
            try {
              const parsed = JSON.parse(readFileSync(subManifest, "utf8")) as {
                name?: unknown;
              };
              if (typeof parsed.name === "string" && parsed.name.trim()) {
                roomName = parsed.name.trim();
              }
            } catch {
              // Keep derived folder name.
            }
            roomDirs.set(entry.name, { name: roomName, dir: subDir });
          }
        }
      }
      if (
        !envRoomsDir &&
        existsSync(join(cozyCacheDir, "manifest.json"))
      ) {
        roomDirs.set("cozy-attic", {
          name: "Cozy Attic Lounge",
          dir: cozyCacheDir,
        });
      }

      const extra = loadEnv(server.config.mode, server.config.envDir, "SPELLWAKE_")
        .SPELLWAKE_DEV_ROOM_PACK?.trim();
      if (extra && !envRoomsDir && server.config.mode === "development") {
        const manifest = JSON.parse(readFileSync(join(extra, "manifest.json"), "utf8"));
        if (!manifest.id || !manifest.name || roomDirs.has(manifest.id)) {
          throw new Error("Expected a uniquely named local room pack");
        }
        roomDirs.set(manifest.id, { name: manifest.name, dir: extra });
      }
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
          if (externalCatalogFile) {
            if (!existsSync(externalCatalogFile)) {
              res.statusCode = 404;
              res.end();
              return;
            }
            matchRooms(req, res, JSON.parse(readFileSync(externalCatalogFile, "utf8")));
            return;
          }
          const rooms = Array.from(roomDirs.entries()).map(([id, info]) => ({
            id,
            name: info.name,
            maxSeats: 6,
            tableMode: "native",
            manifestPath: `${id}/manifest.json`,
          }));
          matchRooms(req, res, {
            version: 1,
            defaultRoomId: rooms[0]?.id,
            dracoPath: "draco/",
            ...(localTexturesDir && existsSync(localTexturesDir)
              ? { texturesBasePath: "textures/" }
              : {}),
            rooms,
          });
          return;
        }

        const serveSafeFile = (baseDir: string, rel: string): boolean => {
          const full = resolve(baseDir, rel);
          if (!full.startsWith(resolve(baseDir))) return false;
          if (!existsSync(full) || !statSync(full).isFile()) return false;
          const mime =
            MIME_BY_EXT[extname(full).toLowerCase()] ??
            "application/octet-stream";
          res.setHeader("Content-Type", mime);
          res.setHeader("Cache-Control", "no-store");
          res.end(readFileSync(full));
          return true;
        };

        if (cleanPath.startsWith("draco/")) {
          if (serveSafeFile(dracoDir, cleanPath.slice("draco/".length))) return;
        }

        if (
          cleanPath.startsWith("textures/") &&
          localTexturesDir &&
          existsSync(localTexturesDir)
        ) {
          if (
            serveSafeFile(localTexturesDir, cleanPath.slice("textures/".length))
          ) {
            return;
          }
        }

        const slashIdx = cleanPath.indexOf("/");
        if (slashIdx > 0) {
          const roomId = cleanPath.slice(0, slashIdx);
          const rel = cleanPath.slice(slashIdx + 1);
          const entry = roomDirs.get(roomId);
          if (entry && serveSafeFile(entry.dir, rel)) return;
        }

        next();
      });

      server.middlewares.use("/__dev-refs", (req, res, next) => {
        if (!existsSync(devRefsDir)) return next();
        const rawUrl = (req.url ?? "/").split("?")[0] ?? "/";
        const cleanPath = rawUrl.replace(/^\/+/, "");
        if (!cleanPath) return next();
        const full = resolve(devRefsDir, cleanPath);
        if (!full.startsWith(resolve(devRefsDir))) return next();
        if (!existsSync(full) || !statSync(full).isFile()) return next();
        const mime =
          MIME_BY_EXT[extname(full).toLowerCase()] ??
          "application/octet-stream";
        res.setHeader("Content-Type", mime);
        res.setHeader("Cache-Control", "public, max-age=3600");
        res.end(readFileSync(full));
      });

      // Dev-only middleware serving the 27 locked portrait seals (baked 512px 2D WebPs
      // and 3D GLBs) directly from work/portrait-seals-{2d,glb} without copying private binaries into git.
      const devSeal2dDir = resolve(repoRoot, "work/portrait-seals-2d");
      const devSealGlbDir = resolve(repoRoot, "work/portrait-seals-glb");
      server.middlewares.use((req, res, next) => {
        const rawUrl = (req.url ?? "/").split("?")[0] ?? "/";
        const stripped = rawUrl.replace(/^\/play\//, "/");
        let targetDir: string | null = null;
        let rel: string | null = null;
        if (stripped.startsWith("/seals/2d/")) {
          targetDir = devSeal2dDir;
          rel = stripped.slice("/seals/2d/".length);
        } else if (stripped.startsWith("/seals/glb/")) {
          targetDir = devSealGlbDir;
          rel = stripped.slice("/seals/glb/".length);
        }
        if (!targetDir || !rel || !existsSync(targetDir)) return next();
        const full = resolve(targetDir, rel);
        if (!full.startsWith(resolve(targetDir))) return next();
        if (!existsSync(full) || !statSync(full).isFile()) return next();
        const mime =
          MIME_BY_EXT[extname(full).toLowerCase()] ??
          "application/octet-stream";
        res.setHeader("Content-Type", mime);
        res.setHeader("Cache-Control", "public, max-age=3600");
        res.end(readFileSync(full));
      });

      // Dev-only fallback serving approved runtime assets (logo.svg, coin.svg,
      // 3D deck-box GLB + PBR maps, mana symbols, ranks, fonts) from local cache
      // without placing private spellwake-assets files into the public code repo.
      server.middlewares.use((req, res, next) => {
        if (!existsSync(devAppRuntimeDir)) return next();
        const rawUrl = (req.url ?? "/").split("?")[0] ?? "/";
        const stripped = rawUrl.replace(/^\/play\//, "/").replace(/^\/+/, "");
        if (!stripped || stripped.startsWith("src/") || stripped.startsWith("@")) {
          return next();
        }
        const full = resolve(devAppRuntimeDir, stripped);
        if (!full.startsWith(resolve(devAppRuntimeDir))) return next();
        if (!existsSync(full) || !statSync(full).isFile()) return next();
        const mime =
          MIME_BY_EXT[extname(full).toLowerCase()] ??
          "application/octet-stream";
        res.setHeader("Content-Type", mime);
        res.setHeader("Cache-Control", "public, max-age=3600");
        res.end(readFileSync(full));
      });
    },
  };
}

const SITE_WEBMANIFEST = JSON.stringify(
  {
    name: "Spellwake",
    short_name: "Spellwake",
    description:
      "Free, open source MTG for the community. Play any card in Open Play, or collect, trade, and compete with zero pay-to-win.",
    start_url: "/",
    display: "standalone",
    background_color: "#070d14",
    theme_color: "#070d14",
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

const ROBOTS_TXT = "User-agent: *\nAllow: /\n";

/**
 * Serves and emits static web metadata files (`site.webmanifest` and
 * `robots.txt`) that contain no private artwork and must always ship in web
 * builds even when `apps/play/public/` is regenerated by `prepare-assets.ts`.
 */
function webSeoStaticPlugin(): Plugin {
  return {
    name: "spellwake-web-seo-static",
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
          res.end(ROBOTS_TXT);
          return;
        }
        next();
      });
    },
    generateBundle() {
      this.emitFile({
        type: "asset",
        fileName: "site.webmanifest",
        source: SITE_WEBMANIFEST,
      });
      this.emitFile({
        type: "asset",
        fileName: "robots.txt",
        source: ROBOTS_TXT,
      });
    },
  };
}

export default defineConfig(({ mode, isPreview }) => ({
  define: isPreview ? {} : { __SPELLWAKE_PATHS__: JSON.stringify(emblemPaths()) },
  plugins: [
    react(),
    vanillaExtractPlugin(),
    localSceneRoomsDevPlugin(),
    webSeoStaticPlugin(),
  ],
  base: mode === "subpath" ? "/play/" : "/",
  clearScreen: false,
  css: { postcss: { plugins: [designPixels()] } },
  build: {
    outDir: mode === "tauri" ? "dist-tauri" : "dist",
    rollupOptions: {
      input: {
        app: mainEntry,
        privacy: fileURLToPath(
          new URL("./privacy/index.html", import.meta.url),
        ),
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
