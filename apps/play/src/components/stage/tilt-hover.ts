import type { PointerEvent } from "react";

export type TiltHoverOptions = {
  /** Maximum X-axis tilt in degrees (vertical pointer movement). Default 12. */
  maxX?: number;
  /** Maximum Y-axis tilt in degrees (horizontal pointer movement). Default 14. */
  maxY?: number;
  /** Hover zoom scale factor applied to the inner artwork. Default 1.035. */
  scale?: number;
};

/**
 * Shared pointer-tracked 3D tilt + subtle zoom handlers for browse grid tiles.
 * Writes `--sw-tilt-x`, `--sw-tilt-y`, and `--sw-tilt-scale` directly to the
 * hovered element so CSS transitions stay silky with zero React re-renders.
 */
export function tiltHoverHandlers<T extends HTMLElement = HTMLElement>(
  options: TiltHoverOptions = {},
): {
  onPointerMove: (event: PointerEvent<T>) => void;
  onPointerLeave: (event: PointerEvent<T>) => void;
} {
  const maxX = options.maxX ?? 12;
  const maxY = options.maxY ?? 14;
  const scale = String(options.scale ?? 1.035);

  return {
    onPointerMove(event: PointerEvent<T>): void {
      const rect = event.currentTarget.getBoundingClientRect();
      const nx =
        (event.clientX - rect.left) / Math.max(1, rect.width) - 0.5;
      const ny =
        (event.clientY - rect.top) / Math.max(1, rect.height) - 0.5;
      event.currentTarget.style.setProperty(
        "--sw-tilt-x",
        `${(-ny * maxX).toFixed(2)}deg`,
      );
      event.currentTarget.style.setProperty(
        "--sw-tilt-y",
        `${(nx * maxY).toFixed(2)}deg`,
      );
      event.currentTarget.style.setProperty("--sw-tilt-scale", scale);
    },
    onPointerLeave(event: PointerEvent<T>): void {
      event.currentTarget.style.setProperty("--sw-tilt-x", "0deg");
      event.currentTarget.style.setProperty("--sw-tilt-y", "0deg");
      event.currentTarget.style.setProperty("--sw-tilt-scale", "1");
    },
  };
}
