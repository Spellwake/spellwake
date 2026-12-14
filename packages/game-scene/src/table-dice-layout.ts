import type { SeatPlaymatWorldPose } from "./seat-seals-3d";

// Distances in table units. Reserve the rotating envelope, not just the
// footprint of the face that happens to be down.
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
const column: Pattern = {
  d20: [0, 0], d12: [0, -1.19], d10: [0, -2.26], d8: [0, 2.4],
  d6: [0, 1.27], d4: [0, -3.32], coin: [0, 3.48],
};

type Setting = readonly [distanceLeft: number, depth: number, pattern: Pattern];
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
  "the-glasshouse": [slim, slim],
  "dragons-vault": [near, far],
  "moonveil-shrine": [[11.7, 8.4, narrow], [11.7, 10, narrow]],
  "druids-circle": [near, far],
  "frostpine-refuge": [[12.3, 11.1, cluster], far],
  deepforge: [[11.7, 10, narrow], far],
  "mothlight-hollow": [near, far],
};

export function dicePosition(
  room: string, mat: SeatPlaymatWorldPose, reversed: boolean, seats: number, piece: TablePiece,
) {
  const sign = mat.cz < 0 ? -1 : 1;
  const side = (sign < 0) !== reversed ? 1 : 0;
  // The gap between neighbouring mats is 1.175 units wide. Center the
  // column exactly in this gap even at a six-seat table.
  const [left, depth, pattern] = seats > 2
    ? [mat.mw / 2 + mat.mh * 0.68 / 14, 8.45, column] as const
    : settings[room]?.[side] ?? slim;
  const [x, z] = pattern[piece];
  return { x: mat.cx + sign * (x - left), z: sign * (depth + z) };
}
