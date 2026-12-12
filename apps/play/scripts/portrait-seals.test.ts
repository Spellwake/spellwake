import { expect, test } from "bun:test";
import { PORTRAIT_SEAL_CATALOG } from "@spellwake/rank-emblem/spec";
import { appAssets } from "./app-assets";

test("release assets include both versions of every portrait seal and the aperture manifest", () => {
  const expected = [
    "seals/2d/manifest.json",
    ...PORTRAIT_SEAL_CATALOG.flatMap(({ id }) => [
      `seals/2d/${id}.webp`,
      `seals/glb/${id}.glb`,
    ]),
  ];
  const actual: string[] = appAssets.filter((path) => path.startsWith("seals/"));
  expect(actual.sort()).toEqual(expected.sort());
});
