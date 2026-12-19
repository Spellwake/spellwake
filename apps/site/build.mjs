/* global Buffer, Bun, Response, URL, console, process */
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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
  X,
} from "@spellwake/ui/icons";
import { faVolumeXmark } from "@fortawesome/free-solid-svg-icons/faVolumeXmark";
import { faMobileScreenButton } from "@fortawesome/free-solid-svg-icons/faMobileScreenButton";
import { faWindows } from "@fortawesome/free-brands-svg-icons/faWindows";
import { faApple } from "@fortawesome/free-brands-svg-icons/faApple";
import { faLinux } from "@fortawesome/free-brands-svg-icons/faLinux";
import { faAndroid } from "@fortawesome/free-brands-svg-icons/faAndroid";
import { chapterArt } from "./chapter-art";
import { cardWearTierSpec } from "spellwake-renderer-benchmark/wear-effects";
import { sleevePigment } from "@spellwake/game-scene";
import { deckSleeve, openingHand } from "./hand-cards";
import { resolveSleeve3DSpec } from "../play/src/cosmetics/sleeve-catalog";
import { originalFoilFrame } from "../play/src/cosmetics/card-foils";
import { scryfallImage } from "../play/src/data/scryfall-images";
import { rankPortraits } from "./rank-portraits";
import { installerLinks } from "../play/scripts/installer-links";
import { appAssetSource } from "../play/scripts/release-asset-source";
import { checkRuntimeAsset } from "../play/scripts/check-runtime-asset";
import { crawlFiles, metadata, renderProductCopy, WEBSITE } from "../play/scripts/product-copy.ts";
import { installSteps } from "../play/scripts/mobile-install.ts";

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
const stagedSiteMedia = resolve(root, "../../.release-assets/site");
const video = process.env.SITE_VIDEO
  ? resolve(process.env.SITE_VIDEO)
  : release && existsSync(join(stagedSiteMedia, "gameplay.mp4"))
    ? join(stagedSiteMedia, "gameplay.mp4")
    : join(root, "media", "gameplay.mp4");
const tmp = join(root, "media");
if (inline && process.argv.includes("--serve"))
  throw new Error("Serve the static build without --portable.");
if (release) {
  await import("../play/scripts/public-web-check");
  if (!process.env.SITE_VIDEO && !existsSync(join(stagedSiteMedia, "gameplay.mp4")))
    throw new Error("Supply the release clip explicitly with SITE_VIDEO or run bun run site:release:media.");
}
function runtimePath(name) {
  if (!release && name.startsWith("backgrounds/") && existsSync(join(tmp, name))) return join(tmp, name);
  if (name === "fonts/plus-jakarta-sans.woff2") {
    return import.meta.resolveSync(
      "@fontsource-variable/plus-jakarta-sans/files/plus-jakarta-sans-latin-wght-normal.woff2",
    );
  }
  if (!release) return join(runtime, name);
  const path = join(appAssetSource(), name);
  checkRuntimeAsset(path, name);
  return path;
}
mkdirSync(tmp, { recursive: true });
mkdirSync(dist, { recursive: true });
if (!existsSync(video)) throw new Error("Provide an MP4 using SITE_VIDEO or media/gameplay.mp4.");
// Keep the stand-in texture for the particles in sync with the start of the clip.
const openingFrame = join(tmp, "opening.jpg");
const preExtractedOpening = process.env.SITE_OPENING_IMAGE
  ? resolve(process.env.SITE_OPENING_IMAGE)
  : release && !process.env.SITE_VIDEO && existsSync(join(stagedSiteMedia, "opening.jpg"))
    ? join(stagedSiteMedia, "opening.jpg")
    : null;
const result = spawnSync(
  "ffmpeg",
  [
    "-v",
    "error",
    "-y",
    "-i",
    video,
    "-frames:v",
    "1",
    "-q:v",
    "2",
    "-update",
    "1",
    openingFrame,
  ],
  { stdio: "inherit" },
);
if (result.error || result.status !== 0) {
  if (preExtractedOpening && existsSync(preExtractedOpening)) {
    writeFileSync(openingFrame, readFileSync(preExtractedOpening));
  } else {
    throw result.error ?? new Error("Could not extract the first video frame.");
  }
}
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
function script(name, code) {
  if (inline) return `data:text/javascript;base64,${Buffer.from(code).toString("base64")}`;
  writeFileSync(join(dist, name), code);
  assetMap.set(name, name);
  return "./" + name;
}
const policyUrl = script("policy.js", policy.code);
const mediaUrl = (name) => "media/" + name.replaceAll("/", "-");
function asset(name) {
  if (assetMap.has(name)) return assetMap.get(name);
  if (!/^[a-z0-9./_-]+$/i.test(name) || name.includes("..")) throw new Error("Invalid asset reference");
  const path =
    name === "gameplay.mp4" ? video : name === "opening.jpg" ? join(tmp, name) : runtimePath(name);
  const bytes = readFileSync(path);
  const type = {
    mp4: "video/mp4",
    bin: "application/octet-stream",
    glb: "model/gltf-binary",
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
// The opening animation never waits on Three.js or the cosmetic maps.
const sleeve = resolveSleeve3DSpec(deckSleeve);
if (sleeve?.finishKind !== "charcoal-default-matte") throw new Error("Missing matte deck sleeve");
// Paint from the back forward so the lead card also owns the frontmost hit area.
const handCards = openingHand.toReversed();
const prints = handCards.map(({ finish, set, condition }) => ({
  finish,
  condition,
  originalFrame: originalFoilFrame(finish, set),
}));
const finishes = new Set(prints.map(({ finish }) => finish).filter((finish) => finish !== "nonfoil"));
if (finishes.size) finishes.add("spectrum");
const handMaps = {
  foil: Object.fromEntries([...finishes].map((key) => [key, asset(`cosmetics/foils/${key}.bin`)])),
  film: asset("cosmetics/wear/film.webp"),
  paper: asset("cosmetics/wear/paper.webp"),
};
const materials = await Bun.build({
  entrypoints: [join(root, "src/models.ts")],
  format: "esm",
  target: "browser",
  minify: true,
  define: {
    HAND_MAPS: JSON.stringify(handMaps),
    HAND_PRINTS: JSON.stringify(prints),
    SLEEVE_PIGMENT: JSON.stringify(sleevePigment(sleeve)),
  },
});
if (!materials.success) throw new AggregateError(materials.logs, "Hand materials build failed");
const handUrl = script("models.js", await materials.outputs[0].text());
function renderHand() {
  return renderToStaticMarkup(
    handCards.map(({ name, printing, finish, condition }, i) => {
      const src = scryfallImage(printing, "normal");
      if (!src) throw new Error(`Invalid printing for ${name}`);
      const treatment =
        finish === "nonfoil"
          ? "nonfoil"
          : prints[i].originalFrame
            ? "original frame foil"
            : `${finish} foil`;
      return createElement(
        "button",
        {
          key: printing,
          className: "card",
          hidden: true,
          "aria-label": `${name}, ${treatment}, ${cardWearTierSpec(condition).label} card, Lightly Played ${sleeve.name} sleeve`,
          "aria-pressed": false,
        },
        createElement("img", {
          "data-face": src,
          alt: name,
          hidden: true,
          crossOrigin: "anonymous",
          referrerPolicy: "no-referrer",
          decoding: "async",
          fetchPriority: "low",
        }),
      );
    }),
  );
}
function chapterImage({ sources, sizes, artist, artistUrl }) {
  const available = release ? sources : sources.filter(({ file }) => existsSync(runtimePath(file)));
  const largest = available.at(-1)?.file;
  if (!largest) return "";
  return renderToStaticMarkup(
    createElement("img", {
      fetchPriority: "low",
      decoding: "async",
      src: inline ? asset(largest) : undefined,
      sizes: inline ? undefined : sizes,
      "data-srcset": inline
        ? undefined
        : available.map(({ file, width }) => `${asset(file)} ${width}w`).join(", "),
      "data-artist": artist,
      "data-artist-url": artistUrl,
      alt: "",
    }),
  );
}
function renderRanks() {
  const canvas = createElement("canvas", {
    key: "canvas",
    role: "img",
    "aria-label": rankPortraits.map(({ rank }) => rank).join(", "),
  });
  const seals = rankPortraits.map(({ seal, rank, card, printing }) => {
    const src = scryfallImage(printing, "art_crop");
    if (!src) throw new Error(`Invalid printing for ${card}`);
    return createElement("img", {
      key: seal,
      className: "portrait",
      "data-model": asset(`seals/glb/${seal}.glb`),
      "data-crop": src,
      alt: `${rank} · ${card}`,
      hidden: true,
      crossOrigin: "anonymous",
      referrerPolicy: "no-referrer",
      decoding: "async",
      fetchPriority: "low",
    });
  });
  const credits = createElement(
    "div",
    { className: "portrait-credits", key: "credits", inert: true },
    rankPortraits.map(({ artist, card, artistUrl, printing }) =>
      createElement(
        "a",
        {
          key: printing,
          href: artistUrl,
          target: "_blank",
          rel: "noopener noreferrer",
          title: `${card} by ${artist}`,
          "aria-label": `${artist}’s website (opens in a new tab)`,
          hidden: true,
        },
        artist,
      ),
    ),
    createElement("span", null, "© Wizards of the Coast LLC"),
  );
  return renderToStaticMarkup([canvas, ...seals, credits]);
}
// Only link published installers explicitly selected for this build. No release API at page load.
const packages = {
  windows: {
    windowsX64: ["Windows 64-bit", ".exe", "Run the .exe to install Spellwake."],
  },
  mac: {
    macArm64: ["Apple silicon", ".dmg", "M-series chips · ARM64"],
    macX64: ["Intel Mac", ".dmg", "Core or Xeon · x64"],
  },
  linux: {
    appImage: ["AppImage", ".AppImage", "Portable app · x64"],
    deb: ["Debian / Ubuntu", ".deb", ".deb package · x64"],
  },
};
const unavailable = {
  windows: "The 64-bit Windows installer isn’t available yet.",
  mac: "Downloads for Apple silicon and Intel Macs aren’t available yet.",
  linux: "AppImage and .deb downloads aren’t available yet.",
};
const version = JSON.parse(readFileSync(resolve(root, "../../src-tauri/tauri.conf.json"), "utf8")).version;
const installers = release && version !== "1.0.0"
  ? installerLinks(version)
  : JSON.parse(process.env.SITE_INSTALLERS || "{}");
const formats = { ...packages.windows, ...packages.mac, ...packages.linux };
for (const [key, format] of Object.entries(packages.mac)) {
  const darkKey = key + "Dark";
  formats[darkKey] = format;
  if (Object.hasOwn(installers, darkKey) &&
      (typeof installers[key] !== "string" || installers[darkKey] !== installers[key].replace(/\.dmg$/, "-dark.dmg")))
    throw new Error("Mismatched Mac installer for " + darkKey);
}
for (const [key, url] of Object.entries(installers)) {
  if (
    !Object.hasOwn(formats, key) ||
    typeof url !== "string" ||
    !/^https:\/\/github\.com\/Spellwake\/spellwake\/releases\/download\/[\w.-]+\/[\w.%+-]+$/.test(url) ||
    !url.endsWith(formats[key][1])
  )
    throw new Error("Invalid desktop installer for " + key);
}
function renderInstallers(platform) {
  const links = Object.entries(packages[platform])
    .filter(([key]) => installers[key])
    .map(([key, [label, extension, detail]]) =>
      createElement(
        "div",
        { className: "installer", "data-package": key },
        createElement(
          "div",
          { className: "package-info" },
          createElement("strong", null, label),
          createElement("span", null, detail),
        ),
        createElement(
          "a",
          {
            href: installers[key],
            "data-dark-href": installers[key + "Dark"],
            "aria-label": `Download for ${label} ${extension}`,
          },
          createElement(Download),
          "Download",
        ),
      ),
    );
  if (!links.length)
    return renderToStaticMarkup(createElement("p", { className: "unavailable" }, unavailable[platform]));
  return renderToStaticMarkup(
    createElement(
      "div",
      { className: "installers" },
      ...links,
      platform === "mac" &&
        createElement(
          "p",
          { className: "install-tip" },
          createElement("span", { className: "chip-help" }, "Check your chip in Apple menu → About This Mac."),
          "Open the .dmg and drag Spellwake to Applications.",
        ),
    ),
  );
}
// Keep the font notices with both distributions, including the single-file copy.
const notices = [
  readFileSync(runtimePath("fonts/lora-OFL.txt"), "utf8"),
  readFileSync(import.meta.resolveSync("@fontsource-variable/plus-jakarta-sans/LICENSE"), "utf8"),
  "Volume Xmark, Mobile Screen Button, Arrow Up From Bracket, Square Plus, Windows, Apple, Linux and Android by Fonticons, Inc. · Font Awesome Free https://fontawesome.com/ · CC BY 4.0 https://creativecommons.org/licenses/by/4.0/",
];
// Render shared application icons once for the static page.
function glyph({ icon: [width, height, , , path] }, size = Math.max(width, height)) {
  return () =>
    createElement(
      "svg",
      {
        viewBox: `${(width - size) / 2} ${(height - size) / 2} ${size} ${size}`,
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
  VolumeMuted: glyph(faVolumeXmark, 640),
  Windows: glyph(faWindows),
  Apple: glyph(faApple),
  Linux: glyph(faLinux),
  Phone: glyph(faMobileScreenButton),
  Android: glyph(faAndroid),
  X,
};
// Keep the hover-only player and paths out of the opening HTML.
const ribbon = await Bun.build({
  entrypoints: [join(root, "src/ribbon.ts")],
  format: "esm",
  target: "browser",
  minify: true,
  define: {
    RIBBON_JSON: JSON.stringify(readFileSync(runtimePath("logo-morph.json"), "utf8")),
  },
});
if (!ribbon.success) throw new AggregateError(ribbon.logs, "Ribbon build failed");
const brandUrl = script("ribbon.js", await ribbon.outputs[0].text());
const css = [
  `:root { --divider-cut-x: ${dividerTokens.cutX}; --divider-cut-y: ${dividerTokens.cutY}; }`,
  readFileSync(join(root, "src/style.css"), "utf8"),
  readFileSync(join(root, "src/downloads.css"), "utf8"),
  policyStyle.source,
  "/*!",
  ...notices,
  "*/",
].join("\n");
const html = renderProductCopy(readFileSync(join(root, "index.html"), "utf8"))
  .replace("<!-- METADATA -->", () => metadata(WEBSITE))
  .replaceAll("@policyPage", `${policyOrigin}/${DEFAULT_POLICY_SECTION}`)
  .replace("@policyModule", () => policyUrl)
  .replace("@handModule", () => handUrl)
  .replace("@handMaps", () =>
    inline ? "" : [handMaps.film, handMaps.paper, ...Object.values(handMaps.foil)].join(" "),
  )
  .replace("@handCards", renderHand)
  .replace("@ranks", renderRanks)
  .replace(/@installers\((\w+)\)/g, (_, platform) => renderInstallers(platform))
  .replace(/@installSteps\((iphone|android)\)/g, (_, platform) => installSteps(platform))
  .replace(/@art\((\w+)\)/g, (_, chapter) => chapterImage(chapterArt[chapter]))
  .replace(/@icon\((\w+)\)/g, (_, name) => renderToStaticMarkup(createElement(icons[name])))
  .replace("/* STYLE */", () => css)
  .replace(/@asset\(([^)]+)\)/g, (_, name) => asset(name))
  .replace("@brandModule", () => brandUrl)
  .replace("/* ENGINE */", () => js);
const appRedirects = {
  crucible: {
    title: "Crucible – Where worlds collide",
    description: "Spellwake’s rotating Constructed format.",
    target: "/crucible",
  },
  agreement: {
    title: "Community Agreement – Spellwake",
    description: "Spellwake Community Agreement.",
    target: "/agreement",
  },
  privacy: {
    title: "Privacy Notice – Spellwake",
    description: "Spellwake Privacy Notice.",
    target: "/privacy",
  },
  terms: {
    title: "Terms of Use – Spellwake",
    description: "Spellwake Terms of Use.",
    target: "/terms",
  },
  policy: {
    title: "Community Agreement – Spellwake",
    description: "Spellwake Community Agreement.",
    target: "/agreement",
  },
  install: {
    title: "Install Spellwake",
    description: "Install Spellwake on desktop or mobile.",
    target: "/install",
  },
};
const redirectHtml = ({ title, description, destination }) => `<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>${title}</title>
    <meta name="description" content="${description}" />
    <meta name="robots" content="noindex, follow" />
    <link rel="canonical" href="${destination}" />
    <meta http-equiv="refresh" content="0; url=${destination}" />
    <script>location.replace(${JSON.stringify(destination)} + location.search + location.hash);</script>
    <style>
      body { margin: 0; min-height: 100vh; display: grid; place-items: center; background: #0e0f12; color: #f1ede4; font: 16px/1.5 system-ui, sans-serif; }
      a { color: #d8c08e; }
    </style>
  </head>
  <body>
    <p>Redirecting to <a href="${destination}">${destination}</a>…</p>
  </body>
</html>
`;
const target = join(dist, inline ? "Spellwake.html" : "index.html");
const crawl = crawlFiles(WEBSITE);
if (!inline) {
  writeFileSync(join(dist, "og-image.png"), readFileSync(runtimePath("og-image.png")));
  for (const [name, content] of Object.entries(crawl)) writeFileSync(join(dist, name), content);
  for (const [slug, page] of Object.entries(appRedirects)) {
    const dir = join(dist, slug);
    mkdirSync(dir, { recursive: true });
    writeFileSync(
      join(dir, "index.html"),
      redirectHtml({ ...page, destination: `${policyOrigin}${page.target}` }),
    );
  }
}
// Retire generated artwork from previous builds that share the output directory.
if (!inline) {
  const current = new Set(assetMap.values());
  for (const name of readdirSync(join(dist, "media"))) {
    if (
      /^(backgrounds-|seals-(2d|glb)-|playmats-|cosmetics-(backs|foils|wear)-).+\.(jpg|webp|bin|glb)$/.test(
        name,
      ) &&
      !current.has("media/" + name)
    ) {
      rmSync(join(dist, "media", name));
    }
  }
}
writeFileSync(target, html);
console.log("Built", target, assetMap.size, "assets");
if (process.argv.includes("--serve")) {
  const redirectFiles = Object.keys(appRedirects).map((slug) => `${slug}/index.html`);
  const allowed = new Set([
    "index.html",
    "og-image.png",
    ...Object.keys(crawl),
    ...redirectFiles,
    ...assetMap.values(),
  ]);
  const playPort = !release && Number(process.env.SITE_PREVIEW_PLAY_PORT);
  const server = Bun.serve({
    hostname: "127.0.0.1",
    port: Number(process.env.PORT || 6236),
    async fetch(request) {
      const rawName = new URL(request.url).pathname.replace(/^\/+|\/+$/g, "");
      const name = !rawName
        ? "index.html"
        : Object.hasOwn(appRedirects, rawName)
          ? `${rawName}/index.html`
          : rawName;
      if (!allowed.has(name)) return new Response("Not found", { status: 404 });
      const file = Bun.file(join(dist, name));
      const headers = { "cache-control": "no-cache" };
      // Only the local install links change. Keep canonical and social URLs public.
      if (name === "index.html" && playPort) {
        const local = (await file.text()).replaceAll(
          'href="https://app.spellwake.com/install/',
          `href="http://127.0.0.1:${playPort}/install/`,
        );
        return new Response(local, { headers: { ...headers, "content-type": "text/html; charset=utf-8" } });
      }
      return new Response(file, { headers });
    },
  });
  console.log(server.url.href);
}
