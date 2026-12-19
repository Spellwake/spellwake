import { MathUtils, Mesh, MeshBasicMaterial, type Object3D } from "three";

// Older packs turn the water down inside the bank. Work in the garden's
// local frame (+Z downstream), before the room is scaled or the garden bobs.
export function fitIslandOutlet(island: Object3D): void {
  if (island.userData.skyOutlet) return;
  const water = island.children.find(o => o.userData.skyWater);
  if (!(water instanceof Mesh)) return;
  const points = water.geometry.getAttribute("position");
  const uv = water.geometry.getAttribute("uv");
  if (!points || !uv) return;

  // The end rings are 2.52 island radii apart. Average the cross sections
  // to remove the individual stream thicknesses without relying on index order.
  let top = 0, bottom = 0, starts = 0, ends = 0;
  let halfWidth = 0;
  for (let i = 0; i < points.count; i++) {
    halfWidth = Math.max(halfWidth, Math.abs(points.getX(i)));
    if (uv.getY(i) === 0) { top += points.getY(i); starts++; }
    if (uv.getY(i) === 1) { bottom += points.getY(i); ends++; }
  }
  if (!starts || !ends) return;
  const radius = (top / starts - bottom / ends) / 2.52;
  if (!(radius > 0 && halfWidth > 0)) return;

  for (const child of island.children) {
    if (!(child instanceof Mesh)) continue;
    if (child === water) {
      for (let i = 0; i < points.count; i++) {
        const t = uv.getY(i);
        // Keep the spring in the pool and carry the crest past the basalt
        // before gravity takes over. Preserve each strand's cross section.
        const x = points.getX(i);
        const inlet = 1 - MathUtils.smoothstep(t, 0, .125);
        points.setX(i, x * (1 - .26 * inlet));
        points.setZ(i, points.getZ(i) + radius * (.34 * (1 - Math.exp(-8 * t)) - .064 * inlet));
        // Continuous U across the sheet, instead of one flat band per strand.
        uv.setX(i, .5 + .5 * x / halfWidth);
      }
      uv.needsUpdate = true;
    } else if (child.material instanceof MeshBasicMaterial && child.material.name === "Spring pasture") {
      const bank = child.geometry.getAttribute("position");
      for (let i = 0; i < bank.count; i++) {
        const x = Math.abs(bank.getX(i)) / radius;
        const z = bank.getZ(i) / radius;
        if (z < .32 || x > .59) continue;
        const bed = MathUtils.smoothstep(z, .32, .53) * (1 - MathUtils.smoothstep(x, .36, .59));
        const y = bank.getY(i) / radius;
        bank.setY(i, radius * (y - bed * .90 * Math.max(0, y - .115)));
        bank.setZ(i, radius * (z - bed * .80 * Math.max(0, z - .86)));
      }
    } else continue;
    child.geometry.getAttribute("position").needsUpdate = true;
    child.geometry.computeBoundingBox();
    child.geometry.computeBoundingSphere();
  }
  island.userData.skyOutlet = true;
}
