import { sleeveFilmKind } from "../../../packages/game-scene/src/cosmetic-sleeve-3d";
import { resolveSleeveFinish } from "../src/cosmetics/card-backs";
import { expect, test } from "bun:test";
import { specialtyFinish } from "../../../packages/game-scene/src/specialty-sleeve";
import { LOCKED_SLEEVE_AND_BACK_SPECS, PATREON_SLEEVE_AND_BACK_SPECS } from "../src/cosmetics/sleeve-catalog";
import { appAssets } from "./app-assets";
import { sleeveAssets } from "./sleeve-assets";

test("every Specialty finish ships its studio maps and flat artwork", () => {
  const paths = ["cosmetics/sleeves/clear.webp"];
  const modes = new Set<number>();
  for (const spec of LOCKED_SLEEVE_AND_BACK_SPECS) {
    const finish = specialtyFinish(spec.premiumSlug);
    if (!finish) continue;
    expect(spec.finishKind).toBe("premium-pbr");
    modes.add(finish.mode);
    for (const suffix of ["svg", "png", "webp"]) {
      paths.push(finish.path.slice(1) + "." + suffix);
    }
  }
  expect(modes.size).toBe(5);
  expect(paths).toHaveLength(16);
  expect(paths.sort()).toEqual(
    appAssets.filter((path) => path.startsWith("cosmetics/sleeves/")).sort(),
  );
  expect(specialtyFinish("blood_ruby_lacquer")).toBeNull();
  expect(specialtyFinish("spellwake_gilded_flagship")).toBeNull();
});

test("release includes every collector map and no retired Specialty materials", () => {
  const expected = [
    "materials/sleeves/film/matte-normal.webp",
    "materials/sleeves/film/matte-surface.webp",
    "materials/sleeves/film/gloss-normal.webp",
    "materials/sleeves/film/gloss-surface.webp",
  ];
  for (const spec of LOCKED_SLEEVE_AND_BACK_SPECS) {
    const slug = spec.defaultBackStyle === "spellwake-gilded-store"
      ? "spellwake_gilded_flagship"
      : spec.premiumSlug;
    if (!slug || specialtyFinish(slug)) continue;
    for (const channel of ["albedo", "normal", "metallic", "roughness", "ao"]) {
      expected.push(`materials/sleeves/premium/${slug}_${channel}.png`);
    }
  }
  expect(expected).toHaveLength(39);
  expect<string[]>([...sleeveAssets].sort()).toEqual(expected.sort());
  expect<string[]>(appAssets.filter((path) => path.startsWith("materials/sleeves/")).sort()).toEqual(expected);
});

test("only the 28 standard and five supporter sleeves use the common film", () => {
  const counts = { matte: 0, gloss: 0 };
  for (const spec of [...LOCKED_SLEEVE_AND_BACK_SPECS, ...PATREON_SLEEVE_AND_BACK_SPECS]) {
    const kind = sleeveFilmKind(spec);
    if (["bare-card", "premium-pbr", "clear-rigid-toploader"].includes(spec.finishKind)) {
      expect(kind).toBeNull();
      continue;
    }
    expect(kind).toBe(resolveSleeveFinish(spec.id) === "matte" ? "matte" : "gloss");
    if (kind) counts[kind]++;
  }
  expect(counts).toEqual({ matte: 18, gloss: 15 });
});

test("Midnight ships one shared sleeve plate, two finishes and the engraved paper back", () => {
  expect(appAssets.filter((path) => path.startsWith("cosmetics/midnight/")).sort()).toEqual([
    "cosmetics/midnight/back-ink.webp",
    "cosmetics/midnight/back-leaf.webp",
    "cosmetics/midnight/back-relief.webp",
    "cosmetics/midnight/gloss-leaf.webp",
    "cosmetics/midnight/matte-leaf.webp",
    "cosmetics/midnight/sleeve-ink.webp",
    "cosmetics/midnight/sleeve-relief.webp",
  ]);
});
