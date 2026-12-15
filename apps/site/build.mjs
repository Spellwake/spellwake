/* global Buffer, Bun, Response, URL, console, process */
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { homedir } from "node:os";
import { spawnSync } from "node:child_process";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { build } from "vite";
import { vanillaExtractPlugin } from "@vanilla-extract/vite-plugin";
import { dividerTokens } from "@spellwake/ui/dividers";
import { DEFAULT_POLICY_SECTION } from "@spellwake/ui/policy/sections";
import {
  ArrowDown,
  ArrowRight,
  ArrowUp,
  ArrowUpRight,
  Discord,
  Download,
  Globe,
  Handshake,
  Paintbrush,
  Patreon,
  Volume2,
} from "@spellwake/ui/icons";
import { faVolumeXmark } from "@fortawesome/free-solid-svg-icons/faVolumeXmark";
import { chapterArt, siteBackgrounds } from "./chapter-art";
import { appAssetSource, tableAssetSource } from "../play/scripts/release-asset-source";
import { checkRuntimeAsset } from "../play/scripts/check-runtime-asset";
import { renderProductCopy } from "../play/scripts/product-copy.ts";

const root = import.meta.dir;
const inline = process.argv.includes("--portable");
const dist = join(root, inline ? "review" : "dist");
const release = process.env.SPELLWAKE_RELEASE_ASSETS === "true";
const policyOrigin = release
  ? "https://app.spellwake.com"
  : (await import("../../scripts/dev-local")).LOCAL_WEB_URL;
const runtime =
  process.env.SPELLWAKE_RUNTIME_ASSETS ||
  process.env.SPELLWAKE_DEV_RUNTIME_ASSETS_DIR ||
  join(homedir(), ".cache", "sw-app-runtime");
const video = process.env.SITE_VIDEO ? resolve(process.env.SITE_VIDEO) : join(root, "media", "gameplay.mp4");
const tmp = join(root, "media");
if (inline && process.argv.includes("--serve")) throw new Error("Serve the static build without --portable.");
if (release) {
  await import("../play/scripts/public-web-check");
  if (!process.env.SITE_VIDEO) throw new Error("Supply the release clip explicitly with SITE_VIDEO.");
}
function runtimePath(name) {
  if (!release && name.startsWith("backgrounds/") && existsSync(join(tmp, name))) return join(tmp, name);
  if (name === "fonts/plus-jakarta-sans.woff2") {
    return import.meta.resolveSync(
      "@fontsource-variable/plus-jakarta-sans/files/plus-jakarta-sans-latin-wght-normal.woff2",
    );
  }
  if (!release) return join(runtime, name);
  const path = join(name.startsWith("playmats/") ? tableAssetSource() : appAssetSource(), name);
  checkRuntimeAsset(path, name);
  return path;
}
mkdirSync(tmp, { recursive: true });
mkdirSync(dist, { recursive: true });
if (!existsSync(video)) throw new Error("Provide an MP4 using SITE_VIDEO or media/gameplay.mp4.");
// Keep the stand-in texture for the particles in sync with the start of the clip.
const result = spawnSync(
  "ffmpeg",
  ["-v", "error", "-y", "-i", video, "-frames:v", "1", "-q:v", "2", "-update", "1", join(tmp, "opening.jpg")],
  { stdio: "inherit" },
);
if (result.error || result.status !== 0)
  throw result.error ?? new Error("Could not extract the first video frame.");
const bundle = await Bun.build({
  entrypoints: [join(root, "src/main.ts")],
  format: "iife",
  target: "browser",
  minify: true,
});
if (!bundle.success) throw new AggregateError(bundle.logs, "Browser build failed");
const js = await bundle.outputs[0].text();
const assetMap = new Map();
// The reader uses the same React component and vanilla-extract styles as the app.
// Keep React and the documents out of the opening animation's bundle.
const { output } = await build({
  root,
  configFile: false,
  publicDir: false,
  plugins: [vanillaExtractPlugin()],
  build: {
    write: false,
    rolldownOptions: {
      input: join(root, "src/policy.tsx"),
      preserveEntrySignatures: "strict",
      onwarn(warning, warn) {
        // This module runs entirely in the browser.
        if (warning.code === "MODULE_LEVEL_DIRECTIVE" && warning.message.includes("use client")) return;
        warn(warning);
      },
    },
  },
});
const policy = output.find((file) => file.type === "chunk" && file.isEntry);
const policyStyle = output.find((file) => file.fileName.endsWith(".css"));
if (!policy || !policyStyle || output.length !== 2)
  throw new Error("Expected a standalone policy module and styles");
const policyUrl = inline
  ? `data:text/javascript;base64,${Buffer.from(policy.code).toString("base64")}`
  : "./policy.js";
if (!inline) {
  writeFileSync(join(dist, policyUrl), policy.code);
  assetMap.set("policy.js", "policy.js");
}
const mediaUrl = (name) => "media/" + name.replaceAll("/", "-");
function asset(name) {
  if (assetMap.has(name)) return assetMap.get(name);
  if (!/^[a-z0-9./_-]+$/i.test(name) || name.includes("..")) throw new Error("Invalid asset reference");
  const path = name === "gameplay.mp4" ? video : name === "opening.jpg" ? join(tmp, name) : runtimePath(name);
  const bytes = readFileSync(path);
  const type = {
    mp4: "video/mp4",
    webp: "image/webp",
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    png: "image/png",
    avif: "image/avif",
    svg: "image/svg+xml",
    woff2: "font/woff2",
  }[name.split(".").pop()];
  const url = inline ? `data:${type};base64,${bytes.toString("base64")}` : mediaUrl(name);
  if (!inline) {
    mkdirSync(join(dist, "media"), { recursive: true });
    writeFileSync(join(dist, url), bytes);
  }
  assetMap.set(name, url);
  return url;
}
function chapterImage({ original, sources, sizes, artist, artistUrl }) {
  const available = release ? sources : sources.filter(({ file }) => existsSync(runtimePath(file)));
  // An offline copy embeds a single full-size image. Local reviews can still
  // use the original JPEG when the runtime cache has no WebP exports.
  const largest = available.at(-1)?.file;
  if (!largest && !existsSync(runtimePath(original))) return "";
  const responsive = !inline && available.length > 0;
  return renderToStaticMarkup(
    createElement("img", {
      fetchPriority: "low",
      decoding: "async",
      src: responsive ? undefined : asset(largest ?? original),
      sizes: responsive ? sizes : undefined,
      "data-srcset": responsive
        ? available.map(({ file, width }) => `${asset(file)} ${width}w`).join(", ")
        : undefined,
      "data-artist": artist,
      "data-artist-url": artistUrl,
      alt: "",
    }),
  );
}
// Keep the font notices with both distributions, including the single-file copy.
const notices = [
  readFileSync(runtimePath("fonts/lora-OFL.txt"), "utf8"),
  readFileSync(import.meta.resolveSync("@fontsource-variable/plus-jakarta-sans/LICENSE"), "utf8"),
  "Volume Xmark by Fonticons, Inc. · Font Awesome Free https://fontawesome.com/icons/volume-xmark · CC BY 4.0 https://creativecommons.org/licenses/by/4.0/",
];
// Render shared application icons once for the static page.
function VolumeMuted() {
  // Center the free glyph in the same square as the app's volume-high icon.
  const [width, height, , , path] = faVolumeXmark.icon;
  return createElement(
    "svg",
    {
      viewBox: `${(width - 640) / 2} ${(height - 640) / 2} 640 640`,
      fill: "currentColor",
      "aria-hidden": true,
    },
    createElement("path", { d: path }),
  );
}
const icons = {
  ArrowDown,
  ArrowRight,
  ArrowUp,
  ArrowUpRight,
  Discord,
  Download,
  Globe,
  Handshake,
  Paintbrush,
  Patreon,
  Volume2,
  VolumeMuted,
};
// The same animation data is available offline without a separate fetch on first hover.
const brandMotion = readFileSync(runtimePath("logo-morph.json"), "utf8").replaceAll("<", "\\u003c");
const css = [
  `:root { --divider-cut-x: ${dividerTokens.cutX}; }`,
  readFileSync(join(root, "src/style.css"), "utf8"),
  policyStyle.source,
  "/*!",
  ...notices,
  "*/",
].join("\n");
const html = renderProductCopy(readFileSync(join(root, "index.html"), "utf8"))
  .replace("@policyPage", `${policyOrigin}/${DEFAULT_POLICY_SECTION}`)
  .replace("@policyModule", () => policyUrl)
  .replace(/@art\((\w+)\)/g, (_, chapter) => chapterImage(chapterArt[chapter]))
  .replace(/@icon\((\w+)\)/g, (_, name) => renderToStaticMarkup(createElement(icons[name])))
  .replace("/* STYLE */", () => css)
  .replace(/@asset\(([^)]+)\)/g, (_, name) => asset(name))
  .replace("/* BRAND MOTION */", () => brandMotion)
  .replace("/* ENGINE */", () => js);
const target = join(dist, inline ? "Spellwake.html" : "index.html");
// A previous local preview can share the same output directory with a release.
if (!inline) {
  for (const file of [...siteBackgrounds, ...Object.values(chapterArt).map(({ original }) => original)]) {
    if (!assetMap.has(file)) rmSync(join(dist, mediaUrl(file)), { force: true });
  }
}
writeFileSync(target, html);
console.log("Built", target, assetMap.size, "assets");
if (process.argv.includes("--serve")) {
  const allowed = new Set(["index.html", ...assetMap.values()]);
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: Number(process.env.PORT || 6236),
    fetch(request) {
      const name = new URL(request.url).pathname.slice(1) || "index.html";
      if (!allowed.has(name)) return new Response("Not found", { status: 404 });
      return new Response(Bun.file(join(dist, name)), { headers: { "cache-control": "no-cache" } });
    },
  });
  console.log(server.url.href);
}
