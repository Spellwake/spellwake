import { assignInlineVars } from "@vanilla-extract/dynamic";
import * as s from "./opening.css";

/** Shared curvature for opening, bottoming and discarding a hand. */
export function handPosition(slot: number, count: number, relative = false) {
  const arc = count > 1 ? (2 * slot) / (count - 1) - 1 : 0;
  return assignInlineVars({
    [s.tilt]: `${arc * 11}deg`,
    [s.sag]: `${arc * arc * 16}%`,
    [s.spread]: `${96 / Math.max(count, 7)}${relative ? "%" : "vw"}`,
  });
}
