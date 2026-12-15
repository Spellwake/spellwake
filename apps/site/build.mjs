import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { homedir } from "node:os";
import { spawnSync } from "node:child_process";

const root = import.meta.dir;
const dist = join(root, "dist");
const runtime = process.env.SPELLWAKE_RUNTIME_ASSETS || join(homedir(), ".cache", "sw-app-runtime");
const video = process.env.SITE_VIDEO ? resolve(process.env.SITE_VIDEO) : join(root, "media", "gameplay.mp4");
const inline = process.argv.includes("--portable");
const tmp = join(root, "media");
mkdirSync(tmp, { recursive: true });
mkdirSync(dist, { recursive: true });
if (!existsSync(video)) throw new Error("Provide an MP4 using SITE_VIDEO or media/gameplay.mp4.");
// Extract the opening frame of the exact cut that will play, so the thread field
// and the video still match when the recording is replaced.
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
function asset(name) {
  if (assetMap.has(name)) return assetMap.get(name);
  if (!/^[a-z0-9./_-]+$/i.test(name) || name.includes("..")) throw new Error("Invalid asset reference");
  const path =
    name === "gameplay.mp4" ? video : name === "opening.jpg" ? join(tmp, name) : join(runtime, name);
  const bytes = readFileSync(path);
  const type = {
    mp4: "video/mp4",
    webp: "image/webp",
    jpg: "image/jpeg",
    svg: "image/svg+xml",
    woff2: "font/woff2",
  }[name.split(".").pop()];
  const url = inline
    ? `data:${type};base64,${bytes.toString("base64")}`
    : "media/" + name.replaceAll("/", "-");
  if (!inline) {
    mkdirSync(join(dist, "media"), { recursive: true });
    writeFileSync(join(dist, url), bytes);
  }
  assetMap.set(name, url);
  return url;
}
const html = readFileSync(join(root, "index.html"), "utf8")
  .replace("/* STYLE */", () => readFileSync(join(root, "src/style.css"), "utf8"))
  .replace(/@asset\(([^)]+)\)/g, (_, name) => asset(name))
  .replace("/* ENGINE */", () => js);
const target = join(dist, inline ? "Spellwake.html" : "index.html");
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
