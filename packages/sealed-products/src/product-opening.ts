import * as THREE from "three";
import type { SealedProductModelKind } from "./product-spec";
import { frameProduct, productRestAngles } from "./product-studio";

// The lid, hinge, sleeve and insert tracks already carry their own easing.
// Give each move time to clear the next and look down into deeper containers.
export const openingMotion = {
  theme_booster: [1520, 0.17],
  prerelease_pack: [1950, 0.35],
  booster_box: [1320, 0.5],
  collector_display_box: [1490, 0.44],
  bundle_box: [1950, 0.36],
  commander_precon_box: [1580, 0.19],
  planeswalker_window_box: [1480, 0.16],
  starter_kit_box: [1560, 0.17],
  secret_lair_sleeve: [1440, 0.14],
  scene_box: [1780, 0.22],
  spellbook_vault: [1700, 0.21],
  collector_vault_box: [1640, 0.24],
  vintage_deck_box: [1500, 0.18],
  multiplayer_board_box: [1620, 0.24],
  master_carton: [1550, 0.65],
  modern_deck_box: [1580, 0.22],
  draft_multipack: [1690, 0.19],
  collector_tin: [1820, 0.14],
  toolkit_box: [1960, 0.54],
  multi_deck_display: [1530, 0.31],
  secret_lair_bundle_box: [2140, 0.49],
  modern_tournament_pack: [1740, 0.24],
} as const satisfies Record<
  Exclude<SealedProductModelKind, "booster_pack">,
  readonly [number, number]
>;

export type BoxKind = keyof typeof openingMotion;

function angle(pivot: THREE.Group, kind: BoxKind, t: number) {
  const lift = THREE.MathUtils.smoothstep(t, 0, 0.88);
  const [pitch, yaw] = productRestAngles(kind);
  pivot.rotation.set(
    THREE.MathUtils.lerp(pitch, openingMotion[kind][1], lift),
    yaw + 0.18 * lift,
    0,
  );
}

/** Plan once in model space. A swinging lid changes the extremal vertex
 * abruptly, so smooth the camera path independently of the animation tracks.
 * Preserve the 12% framing margin by moving back as the focal point shifts.
 */
export function planOpening(
  kind: BoxKind,
  pivot: THREE.Group,
  camera: THREE.PerspectiveCamera,
  pose: (progress: number) => void,
) {
  const steps = 40;
  const samples = Array.from({ length: steps + 1 }, (_, i) => {
    const t = i / steps;
    pose(t);
    angle(pivot, kind, t);
    frameProduct(pivot, camera);
    return camera.position.clone();
  });
  const tangent = Math.tan(THREE.MathUtils.degToRad(camera.fov / 2)) * 0.88;
  const path = samples.map((sample, i) => {
    const centre = new THREE.Vector3();
    // Weighted look-ahead and follow-through, clamping at both ends.
    for (let j = -4; j <= 4; j++)
      centre.addScaledVector(
        samples[THREE.MathUtils.clamp(i + j, 0, steps)]!,
        (5 - Math.abs(j)) / 25,
      );
    const shift = Math.max(
      Math.abs(sample.x - centre.x) / camera.aspect,
      Math.abs(sample.y - centre.y),
    );
    centre.z = Math.max(centre.z, sample.z + shift / tangent);
    return centre;
  });
  // Ease into pulls away from the object without trimming local peaks.
  for (let pass = 0; pass < 3; pass++) {
    const z = path.map((p) => p.z);
    for (let i = 1; i < steps; i++)
      path[i]!.z = Math.max(z[i]!, (z[i - 1]! + 2 * z[i]! + z[i + 1]!) / 4);
  }
  const aim = (progress: number) => {
    const t = Number.isFinite(progress)
      ? THREE.MathUtils.clamp(progress, 0, 1)
      : 0;
    const index = Math.min(steps - 1, Math.floor(t * steps));
    angle(pivot, kind, t);
    camera.position.lerpVectors(
      path[index]!,
      path[index + 1]!,
      t * steps - index,
    );
    pose(t);
  };
  aim(0);
  return aim;
}
