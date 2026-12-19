import type { SeatPlaymatWorldPose } from "./seat-seals-3d";

// Distances in table units. Reserve the rotating envelope, not just the
// footprint of the face that happens to be down.
export const d6HalfSize = 0.34;
export const d20Radius = 0.56;
export const dieRadii = { d20: d20Radius, d12: 0.47, d10: 0.45, d8: 0.45, d6: 0.56, d4: 0.42, coin: 0.405 };
export type TablePiece = keyof typeof dieRadii;
export const tablePieces = Object.keys(dieRadii) as TablePiece[];
type Pattern = Record<TablePiece, readonly [number, number]>;

const cluster: Pattern = {
  d20: [0, 0], d12: [-1.16, 0.12], d10: [-0.84, -1.24], d8: [0.42, -1.32],
  d6: [1.19, -0.01], d4: [-0.52, 1.08], coin: [0.62, 1.1],
};
const opposite: Pattern = {
  d20: [0, 0], d12: [-1.13, 0.22], d10: [-0.52, -1.37], d8: [0.71, -1.38],
  d6: [1.16, -0.41], d4: [-0.49, 1.14], coin: [0.68, 1.74],
};
const narrow: Pattern = {
  d20: [-0.53, 0.09], d12: [0.49, -0.54], d10: [0.47, 0.65], d8: [-0.46, -1.07],
  d6: [-0.55, 1.44], d4: [0.48, 1.82], coin: [0.42, -1.65],
};
// Between the fountain and the cutting, the clear wood tapers toward the player.
const garden: Pattern = {
  d20: [0, 0], d12: [-1.04, -0.56], d10: [1.04, -1.01], d8: [0.97, 0.6],
  d6: [0.04, 1.39], d4: [1.08, 2.23], coin: [0.41, 3.07],
};
// Two staggered rows widen into a loose triangle on the wooden lip.
const corner: Pattern = {
  d20: [-0.47, 0.78], d12: [-0.56, -0.34], d10: [0.51, -0.21], d8: [0.64, 0.88],
  d6: [1.73, 0.58], d4: [-0.43, -1.36], coin: [0.42, -1.17],
};
const islands: Pattern = {
  d20: [0, 0], d12: [0.48, 1], d10: [-0.58, 0.91], d8: [-0.49, -0.98],
  d6: [1.18, -0.07], d4: [-1.06, -0.045], coin: [0.57, -0.89],
};
const column: Pattern = {
  d20: [0, 0], d12: [0, -1.19], d10: [0, -2.26], d8: [0, 2.4],
  d6: [0, 1.27], d4: [0, -3.32], coin: [0, 3.48],
};

type Setting = readonly [distanceLeft: number, depth: number, pattern: Pattern];
const islandCorner: Setting = [12.26, 11.58, islands];
const near: Setting = [12.4, 10, cluster];
const far: Setting = [12.3, 10.5, opposite];
const slim: Setting = [11.06, 8.45, column];

// Measured against both physical sides of the baked rooms. A reversed
// camera swaps which setting the viewer occupies, not where the props are.
const settings: Record<string, readonly [Setting, Setting]> = {
  "arcane-sanctum": [near, far],
  "alchemist-workshop": [near, [12.3, 11.2, opposite]],
  "cartographers-cabin": [[12.3, 10.1, cluster], [12.4, 11, opposite]],
  "clockmakers-loft": [slim, [12.4, 11, opposite]],
  "the-glasshouse": [[12.12, 5.52, garden], [11.55, 8.1, narrow]],
  "vampire-study": [[12.48, 8.06, cluster], [12.8, 9.9, opposite]],
  "dragons-vault": [near, far],
  "floating-islands": [islandCorner, islandCorner],
  "moonveil-shrine": [[11.7, 8.4, narrow], [11.7, 10, narrow]],
  "druids-circle": [near, far],
  "frostpine-refuge": [[12.3, 11.1, cluster], far],
  deepforge: [[11.7, 10, narrow], far],
  "mothlight-hollow": [near, far],
};

export function dicePlacement(
  room: string, mat: SeatPlaymatWorldPose, reversed: boolean, mats: readonly SeatPlaymatWorldPose[],
) {
  const sign = mat.cz < 0 ? -1 : 1;
  const side = (sign < 0) !== reversed ? 1 : 0;
  // Outer settings travel with the props. Interior settings use the actual
  // gap on this player's left, which differs even within a five-seat game.
  let gap = Infinity;
  for (const other of mats) {
    const distance = sign * (mat.cx - other.cx);
    if (distance > 0 && sign * other.cz > 0) {
      gap = Math.min(gap, distance - (mat.mw + other.mw) / 2);
    }
  }
  let setting = settings[room]?.[side] ?? slim;
  if (Number.isFinite(gap)) {
    const center = (mat.mw + gap) / 2;
    if (room === "floating-islands") {
      setting = gap >= 3.8
        ? [mat.mw / 2 + 1.9, islandCorner[1], islands]
        : [center, Math.abs(mat.cz) + mat.mh / 2, corner];
    } else if (gap >= 3.8) setting = [mat.mw / 2 + 2.1, 9.7, cluster];
    else if (gap >= 2.5) setting = [center, 9.3, narrow];
    else setting = [center, Math.abs(mat.cz) + mat.mh / 2, corner];
  } else if (mats.length > 2 && room === "clockmakers-loft" && side === 0) {
    // Keep the end seat clear of the clockwork when the row expands.
    setting = [11.65, 6.4, narrow];
  }
  const [left, depth, pattern] = setting;
  return (piece: TablePiece) => {
    const [x, z] = pattern[piece];
    return { x: mat.cx + sign * (x - left), z: sign * (depth + z) };
  };
}
