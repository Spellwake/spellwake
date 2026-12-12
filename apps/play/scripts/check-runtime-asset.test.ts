import { expect, test } from "bun:test";
import runtimeHashes from "../runtime-hashes.json";
import { appAssets } from "./app-assets";
import { runtimeAssets } from "./runtime-assets";
import { checkRuntimeAsset } from "./check-runtime-asset";

test("every packaged runtime path has exactly one SHA-256 entry", () => {
  expect(Object.keys(runtimeHashes).sort()).toEqual([...appAssets, ...runtimeAssets].sort());
  for (const hash of Object.values(runtimeHashes)) expect(hash).toMatch(/^[0-9a-f]{64}$/);
});

test("missing and mismatched artwork stop preparation", () => {
  const path = "cosmetics/pets/morrow/model.bin";
  expect(() => checkRuntimeAsset(import.meta.path + ".missing", path)).toThrow("missing");
  expect(() => checkRuntimeAsset(import.meta.path, path)).toThrow("Stale runtime asset");
});
