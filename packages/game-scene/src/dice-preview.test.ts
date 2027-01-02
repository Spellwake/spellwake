import { expect, test } from "bun:test";
import * as THREE from "three";
import {
  ALL_COSMETIC_DICE_3D_SPECS,
  buildDice3DAssembly,
  dieLanding,
} from "./cosmetic-dice-3d";
import { createDicePreview, type DicePreviewInput } from "./dice-preview";
import { TabletopPropsRig } from "./tabletop-props";

const sizes = [4, 6, 8, 10, 12, 20] as const;
test("the top triangle of every die landing carries the requested atlas number, upright", () => {
  const built = buildDice3DAssembly(ALL_COSMETIC_DICE_3D_SPECS[0]!, {
    includePolyhedralSet: true,
  });
  for (const n of sizes) {
    const geo = (built[`d${n}`]!.children[0] as THREE.Mesh).geometry;
    const uv = geo.getAttribute("uv"),
      position = geo.getAttribute("position");
    const cols = n === 6 ? 3 : 4,
      rows = n === 6 ? 2 : 5;
    const verticesPerFace = n === 12 ? 9 : n === 6 || n === 10 ? 6 : 3;
    const numbers = new Set<number>();
    for (let i = 0; i < n * verticesPerFace; i += verticesPerFace) {
      const face =
        1 +
        Math.floor(uv.getX(i) * cols) +
        cols * Math.floor((1 - uv.getY(i)) * rows);
      numbers.add(face);
      const q = dieLanding(n, face);
      const vertex = (j: number) =>
        new THREE.Vector3().fromBufferAttribute(position, j).applyQuaternion(q);
      const v = vertex(i);
      for (let k = 1; k < verticesPerFace; k++)
        expect(vertex(i + k).y).toBeCloseTo(v.y, 5);
      expect(v.y).toBeGreaterThan(0);

      const up = n === 6 ? vertex(i + 2).sub(vertex(i + 1)) : v;
      expect(up.z).toBeLessThan(0);
      expect(up.x).toBeCloseTo(0, 5);
    }
    expect(numbers.size).toBe(n);
  }
  built.dispose();
});

test("normal and reduced motion rolls agree, including a change of set during play", () => {
  let anchor!: THREE.Group;
  const rig = new TabletopPropsRig({
    onMount: (root) => {
      anchor = root;
    },
  });
  rig.rollD20(5);
  const first = anchor.children[0]!.children[0];
  rig.setDiceStyle("store-dice-living-flame-glass");
  expect(anchor.children[0]!.children[0]).not.toBe(first);
  for (const mode of ["normal", "reduced"]) {
    rig.configure({
      reducedMotion: mode === "reduced",
    });
    for (const n of sizes) {
      for (let i = 1; i <= n; i++) {
        expect(rig.rollDie(n, i)).toBe(i);
        for (let k = 0; k < 60; k++) rig.step(1 / 60);
        const holder = anchor.children[0]!;
        const selected = holder.children.filter((c) => c.visible);
        expect(selected).toHaveLength(1);
        holder.updateMatrixWorld(true);
        expect(
          new THREE.Box3().setFromObject(selected[0]!, true).min.y,
        ).toBeCloseTo(0, 4);
        expect(
          anchor.children[0]!.quaternion.angleTo(dieLanding(n, i)),
        ).toBeLessThan(1e-6);
      }
    }
    for (const side of ["heads", "tails"] as const) {
      expect(rig.flipCoin(side)).toBe(side);
      for (let k = 0; k < 60; k++) rig.step(1 / 60);
      expect(
        new THREE.Vector3(0, 1, 0).applyQuaternion(
          anchor.children[1]!.quaternion,
        ).y,
      ).toBeCloseTo(side === "heads" ? 1 : -1);
    }
  }
  rig.dispose();
});

test("the first roll or flip only reveals the piece that was requested", () => {
  for (const coin of [true, false]) {
    let anchor!: THREE.Group;
    const rig = new TabletopPropsRig({ onMount: (group) => { anchor = group; } });
    if (coin) rig.flipCoin("heads");
    else rig.rollD20(20);
    rig.step(1 / 60);
    expect(anchor.children.map((group) => group.visible)).toEqual([!coin, coin]);
    rig.dispose();
  }
});

test("cosmetics dice preview displays all seven resting pieces and rolls the clicked die", async () => {
  const prevWindow = (globalThis as { window?: unknown }).window;
  (globalThis as { window?: unknown }).window = {
    matchMedia: () => ({ matches: false }),
  };
  try {
    const hovered: Array<string | null> = [];
    const input: DicePreviewInput = {
      dragX: 0,
      dragY: 0,
      rollRequest: null,
      hoverNdc: null,
      onHoverChange: (piece) => hovered.push(piece),
    };
    const subject = await createDicePreview(ALL_COSMETIC_DICE_3D_SPECS[0]!, input);
    const camera = new THREE.PerspectiveCamera(34, 1, 0.1, 80);
    subject.configureCamera!(camera, 420, 520);

    // Seven dice meshes + seven contact shadows all live in the root group.
    const pieceMeshes = subject.object.children.filter(
      (child): child is THREE.Group => child instanceof THREE.Group,
    );
    expect(pieceMeshes).toHaveLength(7);

    // Verify D4 starts resting flat on a 3-vertex triangular base (not upside-down on its tip).
    const d4 = pieceMeshes[5]!;
    d4.updateMatrixWorld(true);
    const d4Geo = (d4.children[0] as THREE.Mesh).geometry;
    const d4Pos = d4Geo.getAttribute("position");
    const uniqueVerts: THREE.Vector3[] = [];
    for (let i = 0; i < d4Pos.count; i++) {
      const world = new THREE.Vector3()
        .fromBufferAttribute(d4Pos, i)
        .applyMatrix4(d4.matrixWorld);
      if (!uniqueVerts.some((v) => v.distanceTo(world) < 1e-3)) {
        uniqueVerts.push(world);
      }
    }
    const minY = Math.min(...uniqueVerts.map((v) => v.y));
    const maxY = Math.max(...uniqueVerts.map((v) => v.y));
    const baseVerts = uniqueVerts.filter((v) => Math.abs(v.y - minY) < 1e-2);
    expect(baseVerts.length).toBeGreaterThanOrEqual(3);
    expect(maxY - minY).toBeGreaterThan(0.2);

    // Project the D6 center into NDC and click it: only D6 should move.
    const d6 = pieceMeshes[4]!;
    const d20 = pieceMeshes[0]!;
    const d20StartQuat = d20.quaternion.clone();
    const d6StartQuat = d6.quaternion.clone();
    const projected = d6.position.clone().project(camera);

    input.hoverNdc = { x: projected.x, y: projected.y };
    subject.update!(0, { x: 0, y: 0, active: false }, 1 / 60);
    expect(hovered[hovered.length - 1]).toBe("d6");

    input.rollRequest = { seq: 1, ndcX: projected.x, ndcY: projected.y };
    subject.update!(0, { x: 0, y: 0, active: false }, 1 / 60);
    // Advance mid-flight: D6 lifts above its resting height while D20 stays still.
    subject.update!(0.2, { x: 0, y: 0, active: false }, 0.2);
    expect(d6.position.y).toBeGreaterThan(0.5);
    expect(d20.quaternion.angleTo(d20StartQuat)).toBeLessThan(1e-6);

    // Finish the roll: D6 settles back onto the floor with a new face orientation.
    for (let i = 0; i < 40; i += 1) {
      subject.update!(0.2 + i * 0.03, { x: 0, y: 0, active: false }, 0.03);
    }
    expect(d6.quaternion.angleTo(d6StartQuat)).toBeGreaterThan(0.1);
    expect(d20.quaternion.angleTo(d20StartQuat)).toBeLessThan(1e-6);
    subject.dispose();
  } finally {
    (globalThis as { window?: unknown }).window = prevWindow;
  }
});
