import { expect, test } from "bun:test";
import type { SeatPlaymatWorldPose } from "./seat-seals-3d";
import { dicePlacement, dieRadii, tablePieces } from "./table-dice-layout";
import { MAT_CENTER, MAT_DEPTH, TABLE_DEPTH, TABLE_LENGTH, THREE_SEAT_GAP } from "./table-dimensions";

const width = MAT_DEPTH * 24 / 14;
const pitch = width + MAT_DEPTH * 1.36 / 14;

function row(sign: number, ...offsets: number[]): SeatPlaymatWorldPose[] {
  return offsets.map(offset => ({
    seatId: `${sign}/${offset}`, cx: (offsets.length === 3 ? width + THREE_SEAT_GAP : pitch) * offset, cz: sign * MAT_CENTER,
    mw: width, mh: MAT_DEPTH, isViewer: false,
  }));
}

const layouts = [
  [...row(1, 0), ...row(-1, 0)],
  [...row(1, 0), ...row(-1, -0.55, 0.55)],
  [...row(1, -0.62, 0.62), ...row(-1, -0.62, 0.62)],
  [...row(1, -0.55, 0.55), ...row(-1, -1, 0, 1)],
  [...row(1, -1, 0, 1), ...row(-1, -1, 0, 1)],
];

const rooms = [
  "floating-islands", "vampire-study", "the-glasshouse", "arcane-sanctum", "alchemist-workshop",
  "cartographers-cabin", "clockmakers-loft", "dragons-vault", "moonveil-shrine",
  "druids-circle", "frostpine-refuge", "deepforge", "mothlight-hollow",
];
for (const room of rooms) {
  for (const mats of layouts) {
    test(`${room} seats ${mats.length} full sets clear of the mats in both directions`, () => {
      const reversed = mats.map(mat => ({ ...mat, cx: -mat.cx, cz: -mat.cz }));
      const placed: { x: number; z: number; radius: number }[] = [];
      mats.forEach((mat, index) => {
        const position = dicePlacement(room, mat, false, mats);
        const reverse = dicePlacement(room, reversed[index]!, true, reversed);
        const xs = tablePieces.map(piece => position(piece).x);
        if (mats.length > 2 || room === "floating-islands" || room === "the-glasshouse" || room === "vampire-study") {
          expect(Math.max(...xs) - Math.min(...xs)).toBeGreaterThan(0.9);
        }
        for (const piece of tablePieces) {
          const { x, z } = position(piece);
          const radius = dieRadii[piece];
          expect(reverse(piece).x).toBeCloseTo(-x, 8);
          expect(reverse(piece).z).toBeCloseTo(-z, 8);
          expect(Math.abs(x) + radius).toBeLessThan(TABLE_LENGTH / 2);
          expect(Math.abs(z) + radius).toBeLessThan(TABLE_DEPTH / 2 - 0.7);
          for (const other of mats) {
            const dx = Math.max(0, Math.abs(x - other.cx) - other.mw / 2);
            const dz = Math.max(0, Math.abs(z - other.cz) - other.mh / 2);
            expect(Math.hypot(dx, dz)).toBeGreaterThan(radius);
          }
          for (const other of placed) {
            expect(Math.hypot(x - other.x, z - other.z)).toBeGreaterThan(radius + other.radius);
          }
          placed.push({ x, z, radius });
        }
      });
    });
  }
}

test("three seats across keep the entire set close to the player's own corner", () => {
  const mats = row(1, -1, 0, 1);
  for (const mat of mats.slice(1)) {
    const position = dicePlacement("vampire-study", mat, false, mats);
    const left = mat.cx - mat.mw / 2;
    const bottom = mat.cz + mat.mh / 2;
    for (const piece of tablePieces) {
      const { x, z } = position(piece);
      expect(Math.hypot(x - left, z - bottom)).toBeLessThan(2.14);
    }
  }
});
