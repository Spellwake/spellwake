import { expect, test } from "bun:test";
import * as T from "three";
import { ALL_COSMETIC_DICE_3D_SPECS } from "./cosmetic-dice-3d";
import { THREE_SEAT_GAP } from "./table-dimensions";
import { OpeningRoll } from "./opening-roll";
import { seatDice, type TableDiceRoll } from "./seat-dice";
import { buildTableDice } from "./table-dice-set";
import { dieRadii, tablePieces } from "./table-dice-layout";

for (const spec of ALL_COSMETIC_DICE_3D_SPECS) {
  test(spec.id + " fits the room clearances throughout an entire rotation", () => {
    const point = new T.Vector3();
    const set = buildTableDice(spec);
    for (const key of tablePieces) {
      const mesh = set[key]!;
      mesh.updateMatrixWorld(true);
      let radius = 0;
      mesh.traverse(node => {
        if (!(node instanceof T.Mesh)) return;
        const positions = node.geometry.getAttribute("position");
        for (let i = 0; i < positions.count; i++) {
          point.fromBufferAttribute(positions, i).applyMatrix4(node.matrixWorld);
          radius = Math.max(radius, point.length());
        }
      });
      expect(radius, spec.id + " " + key).toBeGreaterThan(0);
      expect(radius, spec.id + " " + key).toBeLessThanOrEqual(dieRadii[key] + 0.00001);
    }
    set.dispose();
  });
}

const mats = [
  { seatId: "me", cx: 0, cz: 6.26, mw: 20.74, mh: 12.1, isViewer: true },
  { seatId: "them", cx: 0, cz: -6.26, mw: 20.74, mh: 12.1, isViewer: false },
];

const sixSeats = mats.flatMap(mat => [0, -1, 1].map(column => ({
  ...mat,
  seatId: column ? mat.seatId + column : mat.seatId,
  cx: column * (mat.mw + THREE_SEAT_GAP),
  isViewer: mat.isViewer && column === 0,
})));

function table() {
  const parent = new T.Group();
  const camera = new T.PerspectiveCamera();
  const canvas = Object.assign(new EventTarget(), {
    style: {},
    getBoundingClientRect: () => ({ left: 0, top: 0, height: 1000, width: 1000 }),
  }) as unknown as HTMLCanvasElement;
  let changes = 0;
  const rolls: TableDiceRoll[] = [];
  const sets = seatDice(parent, canvas, camera, () => changes++, () => true, undefined, roll => rolls.push(roll));
  const meshes = () => parent.getObjectByName("spellwake-seat-dice")!.children.filter(o => o instanceof T.Group);
  function click(mesh: T.Group, drag = false) {
    camera.position.copy(mesh.position);
    camera.position.y = 10;
    camera.up.set(0, 0, -1);
    camera.lookAt(mesh.position);
    camera.updateMatrixWorld(true);
    parent.updateMatrixWorld(true);
    const pointer = (name: string, clientX = 500) => canvas.dispatchEvent(Object.assign(new Event(name), {
      pointerId: 1, button: 0, isPrimary: true, clientX, clientY: 500,
    }));
    pointer("pointerdown");
    if (drag) pointer("pointermove", 530);
    pointer("pointerup");
  }
  return { meshes, click, sets, rolls, changes: () => changes };
}

test.each([mats, sixSeats].map(seats => ({ seats, count: seats.length })))(
  "the rolled die keeps its mesh, face and scale at a $count-seat table", ({ seats }) => {
    const { meshes, sets } = table();
    const roll = new OpeningRoll([{ seat: { seatId: "me" }, diceId: "cream", faces: [17] }]);
    roll.play(() => {});
    roll.update(0, true);
    const die = roll.group.children.find(o => o instanceof T.Group)!;
    const origin = die.position.clone();
    const scale = die.scale.clone();
    const face = die.quaternion.clone();
    sets.sync(seats, [], "arcane-sanctum", false, roll);
    roll.dispose();
    expect(meshes()).toHaveLength(seats.length * 7);
    for (const step of [0, 0.3, 0.6, 0.8, 1]) {
      sets.arrive(step);
      expect(meshes()[0]).toBe(die);
      expect(die.scale.equals(scale)).toBe(true);
      expect(die.quaternion.equals(face)).toBe(true);
      if (!step) expect(die.position.equals(origin)).toBe(true);
    }
    expect(die.position.x).toBeLessThan(-10);
    expect(new T.Box3().setFromObject(die, true).min.y).toBeCloseTo(0.018);
    sets.dispose();
  },
);

test("only local clicks flip a piece and all seven return to the wood on another face", () => {
  const { sets, meshes, click, changes, rolls } = table();
  sets.sync(mats, [], "arcane-sanctum", false);
  const all = meshes();
  click(all[7]!);
  click(all[0]!, true);
  expect(changes()).toBe(0);
  expect(rolls).toEqual([]);
  for (const mesh of all.slice(0, 7)) {
    const down = () => new T.Vector3(0, -1, 0).applyQuaternion(mesh.quaternion.clone().invert());
    const start = down();
    const { x, y, z } = mesh.position;
    click(mesh);
    const now = performance.now();
    sets.update(now + 220, false);
    expect(mesh.position.y).toBeGreaterThan(y + 1);
    sets.update(now + 820, false);
    expect(mesh.position.x).toBe(x);
    expect(mesh.position.z).toBe(z);
    expect(down().dot(start)).toBeLessThan(0.98);
    expect(new T.Box3().setFromObject(mesh, true).min.y).toBeCloseTo(0.018);
  }
  expect(changes()).toBe(7);
  expect(rolls).toEqual([20, 12, 10, 8, 6, 4, 2].map(sides => ({ seatId: "me", sides } as TableDiceRoll)));
  click(all[0]!);
  sets.update(performance.now(), true);
  expect(sets.update(performance.now(), false)).toBe(false);
  sets.dispose();
  click(all[0]!);
  expect(changes()).toBe(8);
});

test("each piece in the six-seat corner can flip without moving a neighbour", () => {
  const { sets, meshes, click } = table();
  sets.sync(sixSeats, [], "vampire-study", false);
  const pieces = meshes();
  expect(pieces).toHaveLength(42);
  for (const piece of pieces.slice(0, 7)) {
    const homes = pieces.map(other => other.position.clone());
    click(piece);
    const now = performance.now();
    sets.update(now + 215, false);
    const moving = pieces.filter((other, i) => !other.position.equals(homes[i]!));
    expect(moving).toHaveLength(1);
    expect(moving[0]).toBe(piece);
    sets.update(now + 820, false);
  }
  sets.dispose();
});
