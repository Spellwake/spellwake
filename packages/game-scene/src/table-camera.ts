import type { LiveMatchSceneState } from "./live-match-scene";
import type { SeatPlaymatWorldPose } from "./seat-seals-3d";
import { dicePlacement, dieRadii, tablePieces } from "./table-dice-layout";

type Stage = LiveMatchSceneState["stage"];

/** The eye always faces along negative Z. x,z are its aim point on the tabletop. */
export type TablePose = {
  x: number;
  z: number;
  distance: number;
  pitch: number;
  overview: boolean;
};

export type PileRow = {
  seatId: string;
  kind: "library" | "graveyard" | "exile";
  face: { rowZ: number; faceY: number; halfDepth: number; offsetZ?: number };
};

/** Use the library's camera correction for the whole corner. Exile shares the
 * bottom card's footprint. The sideways graveyard sits flush with its near edge. */
export function alignPileBases(piles: readonly PileRow[]): void {
  for (const pile of piles) {
    if (pile.kind === "library") continue;
    const library = piles.find(p => p.seatId === pile.seatId && p.kind === "library");
    if (!library) continue;
    const { rowZ, faceY, halfDepth } = library.face;
    const face = pile.face;
    face.offsetZ = Math.sign(face.rowZ - rowZ) * (halfDepth - face.halfDepth);
    face.rowZ = rowZ;
    face.faceY = faceY;
    face.halfDepth = halfDepth;
  }
}

/** Depth of a horizontal face whose projected top and bottom average to the
 * row's screen Y. The top of a tall deck sits higher than the mat, and in
 * perspective the nearer edge of a card projects farther than its far edge. */
export function alignedRowDepth(
  pose: TablePose,
  rowZ: number,
  rowY: number,
  faceY: number,
  halfDepth: number,
): number {
  const sin = Math.sin(pose.pitch);
  const cos = Math.cos(pose.pitch);
  const eyeY = pose.distance * cos;
  const eyeZ = pose.z + pose.distance * sin;
  // Follow the ray through the row to the height of this face.
  const z = rowZ + (faceY - rowY) * (eyeZ - rowZ) / (eyeY - rowY);
  // Solve for the midpoint of the two projected edges, not the projected
  // midpoint. The rationalized form also works for a straight overhead view.
  const depth = (eyeY - faceY) * cos + (eyeZ - z) * sin;
  const skew = halfDepth * halfDepth * sin;
  return z - 2 * skew / (depth + Math.sqrt(depth * depth + 4 * skew * sin));
}

export type CameraDrag = {
  dx: number;
  dy: number;
  originX?: number | undefined;
  originY?: number | undefined;
};

type Framing = Pick<
  LiveMatchSceneState,
  | "stage"
  | "focusedSeatId"
  | "openingFrame"
  | "tilted"
  | "clearTop"
  | "clearBottom"
  | "cameraTuning"
>;

const radians = (degrees: number) => (degrees * Math.PI) / 180;
const clamp = (value: number, min: number, max: number) =>
  Math.max(min, Math.min(value, max));

/**
 * Fit a physical board between the HUD and hand without changing the lens or
 * stretching the mat. A duel shares the home frame. Visiting is always local
 * to the selected mat, even across a two-player table.
 */
export function frameTable(
  mats: readonly SeatPlaymatWorldPose[],
  view: Framing,
  fov: number,
  roomId?: string,
  reversed = false,
): TablePose {
  const { width, height } = view.stage;
  const focused =
    mats.find((mat) => mat.seatId === view.focusedSeatId) ??
    mats.find((mat) => mat.isViewer) ??
    mats[0];
  const overview = !view.tilted;
  const home = !overview && focused?.isViewer;
  const dual = home && mats.length === 2;
  const opening = home && view.openingFrame && mats.length > 2;
  // On narrow screens keep the viewer's column legible. Seats on either
  // side remain reachable through the normal overview and seat controls.
  const visible =
    overview || dual || !focused || (opening && width >= height)
      ? mats
      : opening
        ? mats.filter((mat) => mat.cx === focused.cx)
        : [focused];
  const tune = view.cameraTuning;
  // Two full mats are height-limited on desktop. Look across the table
  // at a shallower angle so the lens can move closer without losing a row.
  // On a narrow phone the horizontal fit already limits the camera.
  const landscape = clamp((width / height - 0.64) / 0.54, 0, 1);
  const homePitch = 30 + 20 * landscape;
  const seatPitch = home ? 30 + 11 * landscape : 35;
  const pitch = clamp(
    radians(overview ? 4 : dual || opening ? homePitch : seatPitch) +
      (tune?.pitchOffsetRad ?? 0),
    0.03,
    0.91,
  );
  const sin = Math.sin(pitch);
  const cos = Math.cos(pitch);
  const focal = height / (2 * Math.tan(radians(fov / 2)));
  if (!focused)
    return { x: 0, z: 0, pitch, distance: (32 * focal) / height, overview };

  const visiting = overview || !focused.isViewer;
  const topBar =
    view.clearTop ??
    Math.min(visiting ? 146 : 96, height * (visiting ? 0.22 : 0.15));
  const bottomBar = view.clearBottom ?? 0;
  const top = clamp(topBar, 0, height * 0.4);
  const bottom = height - clamp(Math.max(14, bottomBar), 0, height * 0.4);
  const halfWidth = width * 0.5 - clamp(width * 0.025, 0, 48);
  const centerX =
    (Math.min(...visible.map((m) => m.cx - m.mw / 2)) +
      Math.max(...visible.map((m) => m.cx + m.mw / 2))) /
    2;
  const centerZ =
    (Math.min(...visible.map((m) => m.cz - m.mh / 2)) +
      Math.max(...visible.map((m) => m.cz + m.mh / 2))) /
    2;

  // Each corner puts a bound on the optical center's vertical displacement:
  // top <= H/2 - focal*(up - shift)/(distance - depth) <= bottom.
  // Intersect these linear limits to find the shortest legal distance.
  let near = 0;
  let lower = -Infinity;
  let upper = Infinity;
  for (const mat of visible) {
    // A mat can be entirely visible while the dice on its left are clipped.
    // Use the resting positions so a toss cannot move the camera.
    if (roomId) {
      const place = dicePlacement(roomId, mat, reversed, mats);
      for (const key of tablePieces) {
        const { x, z } = place(key);
        const radius = dieRadii[key];
        const depth = (z - centerZ + radius) * sin + (2 * radius + 0.018) * cos;
        near = Math.max(near, depth + focal * (Math.abs(x - centerX) + radius) / halfWidth);
      }
    }
    const reach = Math.abs(mat.cx - centerX) + mat.mw / 2;
    for (const side of [-1, 1]) {
      // Account for physical hands and seals behind either row. The local
      // hand is screen-anchored and already accounted for by clearBottom.
      const outside = side === Math.sign(mat.cz);
      // Allow for the far fan above its seal in a duel. Give the whole
      // row extra clearance when visiting or viewing the table from above.
      // A visited near-side fan shares the bottom of the screen with the
      // viewer's own fan, so leave room for its rotated outside corners.
      const rear = !outside
        ? 0
        : mat.isViewer
          ? 2.12
          : dual
            ? 2.95
            : overview || opening || mat.cz > 0
              ? 7.44
              : 6.28;
      const z = mat.cz - centerZ + side * (mat.mh / 2 + rear);
      for (const y of [0, 0.86]) {
        const up = y * sin - z * cos;
        const depth = y * cos + z * sin;
        near = Math.max(near, depth + (focal * reach) / halfWidth);
        lower = Math.max(lower, up * focal - (top - height / 2) * depth);
        upper = Math.min(upper, up * focal - (bottom - height / 2) * depth);
      }
    }
  }
  const d =
    Math.max(near, (lower - upper) / (bottom - top)) *
    (visiting ? 1.02 : 1.005);
  const centered = (lower + upper + (top + bottom - height) * d) / (2 * focal);
  // Keep the life badge just above the resting fan at every aspect ratio.
  const shift = visiting
    ? centered
    : (upper + (bottom - 0.25 - height / 2) * d) / focal;
  return {
    x: centerX + (tune?.lookXOffset ?? 0),
    z: centerZ - shift / cos + (tune?.lookZOffset ?? 0),
    distance: (d + shift * Math.tan(pitch)) * (tune?.distScaleMult ?? 1),
    pitch,
    overview,
  };
}

/** Inverse of the fixed-compass projection at the mat surface. */
export function tablePoint(
  pose: TablePose,
  stage: Stage,
  fov: number,
  x: number,
  y: number,
): { x: number; z: number } {
  const focal = stage.height / (2 * Math.tan(radians(fov / 2)));
  const vertical = (y - stage.height / 2) / focal;
  const sin = Math.sin(pose.pitch);
  const cos = Math.cos(pose.pitch);
  const z = (vertical * pose.distance) / (cos + vertical * sin);
  return {
    x: pose.x + ((x - stage.width / 2) * (pose.distance - z * sin)) / focal,
    z: pose.z + z,
  };
}

/** Keep the grabbed point under the pointer, with resistance past end seats. */
export function dragTable(
  origin: TablePose,
  mats: readonly SeatPlaymatWorldPose[],
  stage: Stage,
  fov: number,
  drag: CameraDrag,
): TablePose {
  if (origin.overview || !mats.length) return origin;
  const x = drag.originX ?? stage.width / 2;
  const y = drag.originY ?? stage.height / 2;
  const before = tablePoint(origin, stage, fov, x, y);
  const after = tablePoint(origin, stage, fov, x + drag.dx, y + drag.dy);
  const bound = (value: number, bounds: number[]) => {
    const edge = clamp(value, Math.min(...bounds), Math.max(...bounds));
    return edge + 2.3 * Math.tanh((value - edge) / 2.3);
  };
  return {
    ...origin,
    x: bound(origin.x + before.x - after.x, [
      origin.x,
      ...mats.map((m) => m.cx),
    ]),
    z: bound(origin.z + before.z - after.z, [
      origin.z,
      ...mats.map((m) => m.cz),
    ]),
  };
}

export type Glide = {
  from: TablePose;
  to: TablePose;
  start: number;
  duration: number;
  rise: number;
  /** Ease apparent scale through larger lens-to-table distance changes. */
  logarithmicDistance?: boolean;
};

export function planGlide(
  from: TablePose,
  to: TablePose,
  start: number,
  quick: boolean,
): Glide {
  const overview = from.overview || to.overview;
  // Six-seat tables scale the study's 14-inch mat to 12.1 world units.
  const delta = Math.hypot(to.x - from.x, to.z - from.z);
  const duration = quick
    ? 165 + Math.min(110, delta * 2.9)
    : overview
      ? 320
      : 245 + Math.min(285, delta * 6.25);
  const rise = overview
    ? 0
    : Math.min(16.4, Math.min(from.distance, to.distance) * 0.26, delta * 0.32);
  return { from, to, start, duration, rise: quick ? rise * 0.4 : rise };
}

/** Smoothly lift above intervening mats. Never rotate the compass or card faces. */
export function sampleGlide(glide: Glide, now: number): TablePose {
  const { from, to, start, duration, rise } = glide;
  const t = clamp((now - start) / duration, 0, 1);
  if (t === 1) return to;
  const k = t * t * (3 - 2 * t);
  const arc = Math.sin(Math.PI * t) ** 2;
  const lerp = (a: number, b: number) => a + (b - a) * k;
  return {
    x: lerp(from.x, to.x),
    z: lerp(from.z, to.z),
    distance: (glide.logarithmicDistance
      ? from.distance * (to.distance / from.distance) ** k
      : lerp(from.distance, to.distance)) + rise * arc,
    pitch: Math.max(
      0.03,
      lerp(from.pitch, to.pitch) - arc * Math.min(0.25, rise * 0.029),
    ),
    overview: to.overview,
  };
}
