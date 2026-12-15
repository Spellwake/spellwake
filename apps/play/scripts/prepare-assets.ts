import { homedir } from "node:os";
import { statSync } from "node:fs";
import { checkRuntimeAsset } from "./check-runtime-asset";
import { checkCardFrameAssets } from "./check-card-frame-assets";
import { copyFile, cp, mkdir, rm } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { appAssets } from "./app-assets";
import { runtimeAssets } from "./runtime-assets";
import { appAssetSource, tableAssetSource } from "./release-asset-source";

const release = process.env.SPELLWAKE_RELEASE_ASSETS === "true";

const output = resolve(import.meta.dir, "../public");

const cache = process.env.SPELLWAKE_DEV_RUNTIME_ASSETS_DIR?.trim() ||
  resolve(homedir(), ".cache/sw-app-runtime");
const table = release ? tableAssetSource() : cache;
const app = release ? appAssetSource() : cache;

const files = [
  ...runtimeAssets.map((path) => ({ source: resolve(table, path), path })),
  ...appAssets.map((path) => ({ source: resolve(app, path), path })),
];
for (const { source, path } of files) checkRuntimeAsset(source, path);
checkCardFrameAssets(resolve(app, "card-frames"));

await rm(output, { recursive: true, force: true });
await Promise.all(files.map(async ({ source, path }) => {
  const destination = resolve(output, path);
  await mkdir(dirname(destination), { recursive: true });
  await copyFile(source, destination);
}));
// These local compositor inputs are independent of the tabletop package.
// Watermarks are excluded so none are copied into the served app bundle.
for (const dir of ["card-frames", "fonts/cards"]) {
  const src = resolve(app, dir);
  if (statSync(src, { throwIfNoEntry: false })?.isDirectory()) {
    await cp(src, resolve(output, dir), {
      recursive: true,
      filter: (p) => {
        const normalized = p.replaceAll("\\", "/");
        if (normalized.endsWith("/watermarks") || normalized.includes("/watermarks/")) {
          return false;
        }
        return (
          statSync(p).isDirectory() ||
          /(?:\.(?:png|webp|woff2)|manifest\.json)$/.test(p)
        );
      },
    });
  }
}
console.info(`Prepared ${files.length} required runtime assets.`);
