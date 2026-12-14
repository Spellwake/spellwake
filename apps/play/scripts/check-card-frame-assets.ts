import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join, relative } from "node:path";

interface FrameFile {
  path: string;
  bytes: number;
  sha256?: string;
}

/** Check the optional private frame pack before replacing the prepared app. */
export function checkCardFrameAssets(root: string): void {
  const path = join(root, "manifest.json");
  if (!existsSync(path)) {
    console.warn("No card frame inventory. The renderer may use fallback frames.");
    return;
  }
  const manifest: {
    assets: Record<string, FrameFile>;
    masks: FrameFile[];
    totalBytes: number;
  } = JSON.parse(readFileSync(path, "utf8"));
  const files = [...Object.values(manifest.assets), ...manifest.masks];
  if (!files.some((file) => file.sha256)) {
    console.warn("Legacy card frame inventory. File hashes and newer frame plates may be missing.");
    return;
  }
  const expected = new Map(files.map((file) => [file.path, file]));
  if (expected.size !== files.length) throw new Error("Duplicate card frame inventory path");
  let bytes = 0;
  for (const file of readdirSync(root, { recursive: true, withFileTypes: true })) {
    if (!file.isFile() || !/\.(png|webp)$/.test(file.name)) continue;
    const source = join(file.parentPath, file.name);
    const key = relative(root, source).replaceAll("\\", "/");
    const entry = expected.get(key);
    if (!entry) throw new Error(`Unlisted card frame: ${key}`);
    const data = readFileSync(source);
    if (data.length !== entry.bytes || createHash("sha256").update(data).digest("hex") !== entry.sha256) {
      throw new Error(`Card frame differs from inventory: ${key}`);
    }
    expected.delete(key);
    bytes += data.length;
  }
  if (expected.size) throw new Error(`Missing card frames: ${[...expected.keys()].join(", ")}`);
  if (bytes !== manifest.totalBytes) throw new Error("Incorrect card frame inventory byte count");
}
