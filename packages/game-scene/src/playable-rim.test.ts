import { expect, test } from "bun:test";
import { Texture } from "three";
import { advanceFlame, createLightGeometry } from "./playable-rim";

test("rounded sleeve corners sample inside their own light texture", () => {
  const geometry = createLightGeometry();
  const uv = geometry.getAttribute("uv");
  const position = geometry.getAttribute("position");
  for (let i = 0; i < uv.count; i++) {
    const u = uv.getX(i);
    const v = uv.getY(i);
    expect(u).toBeGreaterThan(0);
    expect(u).toBeLessThan(1);
    expect(v).toBeGreaterThan(0);
    expect(v).toBeLessThan(1);
    expect(Math.sign(u - 0.5)).toBe(Math.sign(position.getX(i)));
    expect(Math.sign(v - 0.5)).toBe(Math.sign(position.getY(i)));
  }
  geometry.dispose();
});

test("the flame loop advances without re-uploading the shared map", () => {
  const texture = new Texture();
  const initial = texture.version;
  advanceFlame(texture, 0);
  const first = texture.offset.clone();
  advanceFlame(texture, 1000);
  expect(texture.offset.equals(first)).toBe(false);
  advanceFlame(texture, 2000);
  expect(texture.offset.equals(first)).toBe(true);
  expect(texture.version).toBe(initial);
  texture.dispose();
});
