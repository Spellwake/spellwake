import { expect, test } from "bun:test";
import { Texture } from "three";
import { createFoilCache } from "./foil-fields";

test("stills and live cards share inflight maps, loading the glyph plate only for Mana", async () => {
  const calls: string[] = [];
  const acquire = createFoilCache(async (key) => {
    calls.push(key);
    return new Texture();
  });
  const [a, b] = await Promise.all([
    acquire("pattern_foil", false),
    acquire("pattern_foil", true),
  ]);
  expect(calls).toEqual(["pattern_foil", "spectrum", "mana"]);
  expect(a.plate).toBe(b.plate);
  expect(a.lut).toBe(b.lut);
  expect(a.tile).toBeUndefined();
  expect(b.tile).toBeInstanceOf(Texture);
  a.release();
  b.release();
});

test("a failed field can be retried while retaining a good spectrum", async () => {
  let attempts = 0;
  let spectra = 0;
  const acquire = createFoilCache(async (key) => {
    if (key === "spectrum") spectra++;
    if (key === "etched" && attempts++ === 0) throw new Error("interrupted");
    return new Texture();
  });
  await expect(acquire("etched", false)).rejects.toThrow("interrupted");
  const retry = await acquire("etched", false);
  expect(attempts).toBe(2);
  expect(spectra).toBe(1);
  retry.release();
});

test("cache pressure disposes idle textures but preserves a visible card", async () => {
  const disposed: string[] = [];
  const acquire = createFoilCache(async (key) => {
    const texture = new Texture();
    texture.addEventListener("dispose", () => disposed.push(key));
    return texture;
  });
  const active = await acquire("traditional", false);
  for (const finish of [
    "etched",
    "halo",
    "gilded",
    "ripple",
    "surge",
  ] as const) {
    (await acquire(finish, false)).release();
  }
  await Promise.resolve();
  expect(disposed).toEqual(["etched", "halo"]);
  active.release();
  (await acquire("confetti", false)).release();
  await Promise.resolve();
  expect(disposed).toContain("traditional");
  expect(disposed).not.toContain("spectrum");
});
