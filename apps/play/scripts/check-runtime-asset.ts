import { createHash } from "node:crypto";
import { readFileSync, statSync } from "node:fs";
import runtimeHashes from "../runtime-hashes.json" with { type: "json" };

const expected: Readonly<Record<string, string>> = runtimeHashes;

/** Reject missing or stale cache files before replacing a prepared application. */
export function checkRuntimeAsset(source: string, path: string): void {
  if (!statSync(source, { throwIfNoEntry: false })?.isFile()) {
    throw new Error(`Required runtime asset missing: ${source}. Sync the pinned asset package.`);
  }
  const actual = createHash("sha256").update(readFileSync(source)).digest("hex");
  if (actual !== expected[path]) {
    throw new Error(`Stale runtime asset: ${path}. Sync the pinned asset package.`);
  }
}
