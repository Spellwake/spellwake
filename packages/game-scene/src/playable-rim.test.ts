import { expect, test } from "bun:test";
import { createLightGeometry } from "./playable-rim";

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
