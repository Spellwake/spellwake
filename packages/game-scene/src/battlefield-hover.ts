import { edgeClearance } from "./combat-motion";

/** A hovered permanent rises just off its slot. Inspection is what enlarges a card for reading. */
export const BATTLEFIELD_HOVER_SCALE = 1.07;
const HOVER_TILT_RAD = 0.09;
const HOVER_GAP = 0.14;

/** Hover offset for a permanent, given half of its footprint along the tilt. */
export function battlefieldHoverPose(
  restScale: number,
  halfDepth: number,
  reducedMotion: boolean,
): { scale: number; tiltRad: number; liftY: number } {
  const scale = restScale * BATTLEFIELD_HOVER_SCALE;
  const tiltRad = reducedMotion ? 0 : HOVER_TILT_RAD;
  // Keep the lowered edge above the mat at every card size.
  return { scale, tiltRad, liftY: edgeClearance(halfDepth * scale, tiltRad) + HOVER_GAP };
}
