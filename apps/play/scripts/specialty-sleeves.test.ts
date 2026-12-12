import { expect, test } from "bun:test";
import { specialtyFinish } from "../../../packages/game-scene/src/specialty-sleeve";
import { LOCKED_SLEEVE_AND_BACK_SPECS } from "../src/cosmetics/sleeve-catalog";
import { appAssets } from "./app-assets";

test("every Specialty finish ships its studio maps and flat fallback", () => {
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
  expect(
    appAssets.filter((path) => path.startsWith("cosmetics/sleeves/")).sort(),
  ).toEqual(paths.sort());
  expect(specialtyFinish("blood_ruby_lacquer")).toBeNull();
  expect(specialtyFinish("spellwake_gilded_flagship")).toBeNull();
});
