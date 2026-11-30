import { existsSync, createReadStream } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import { designPixels } from "./scripts/design-pixels";
import react from "@vitejs/plugin-react";
import { vanillaExtractPlugin } from "@vanilla-extract/vite-plugin";

const mainEntry = fileURLToPath(new URL("./index.html", import.meta.url));
const repoRoot = fileURLToPath(new URL("../..", import.meta.url));
const localSeal2dDir = path.join(repoRoot, "work", "meshy-seal-2d");
const localSealGlbDir = path.join(repoRoot, "work", "meshy-seal-glb");

/** Serves locked local portrait seal exports under `/seals/{2d,glb}` in dev without copying binaries into git. */
function localPortraitSealsPlugin(): Plugin {
  return {
    name: "spellwake-local-portrait-seals",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const rawUrl = req.url?.split("?")[0] ?? "";
        const match = rawUrl.match(/(?:^|\/play)\/seals\/(2d|glb)\/([a-z0-9-]+\.(?:webp|glb|json))$/i);
        if (!match) return next();
        const [, kind, filename] = match;
        const baseDir = kind === "2d" ? localSeal2dDir : localSealGlbDir;
        const filePath = path.join(baseDir, path.basename(filename!));
        if (!existsSync(filePath)) return next();
        const mime = filename!.endsWith(".webp")
          ? "image/webp"
          : filename!.endsWith(".glb")
            ? "model/gltf-binary"
            : "application/json; charset=utf-8";
        res.setHeader("Content-Type", mime);
        res.setHeader("Cache-Control", "no-store");
        createReadStream(filePath).pipe(res);
      });
    },
  };
}

export default defineConfig(({ mode }) => ({
  plugins: [react(), vanillaExtractPlugin(), localPortraitSealsPlugin()],
  base: mode === "tauri" || mode === "web" ? "/" : "/play/",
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
