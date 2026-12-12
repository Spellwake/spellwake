import { expect, test } from "bun:test";
import { specialtyFinish } from "../../../packages/game-scene/src/specialty-sleeve";
import { LOCKED_SLEEVE_AND_BACK_SPECS } from "../src/cosmetics/sleeve-catalog";
import { appAssets } from "./app-assets";
import { sleeveAssets } from "./sleeve-assets";

test("every Specialty finish ships its studio maps and flat artwork", () => {
  const paths = ["cosmetics/sleeves/clear.svg", "cosmetics/sleeves/clear.webp"];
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
  expect(paths).toHaveLength(17);
  expect(paths.sort()).toEqual(
    appAssets.filter((path) => path.startsWith("cosmetics/sleeves/")).sort(),
  );
  expect(specialtyFinish("blood_ruby_lacquer")).toBeNull();
  expect(specialtyFinish("spellwake_gilded_flagship")).toBeNull();
});

test("release includes every collector map and no retired Specialty materials", () => {
  const expected = [
    "materials/sleeves/sleeve_gloss_normal.png",
    "materials/sleeves/sleeve_gloss_ao.png",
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
  expect(expected).toHaveLength(37);
  expect<string[]>([...sleeveAssets].sort()).toEqual(expected.sort());
  expect<string[]>(appAssets.filter((path) => path.startsWith("materials/sleeves/")).sort()).toEqual(expected);
});
