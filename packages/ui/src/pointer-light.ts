import type { PointerEvent } from "react";

/**
 * Writes pointer coordinates (`--spot-x`, `--spot-y`) directly onto an
 * element's inline style so radial light-refraction sheens track the cursor
 * at display refresh rate with zero React re-renders.
 */
export function trackPointerLight<E extends HTMLElement>(
  event: PointerEvent<E>,
): void {
  const el = event.currentTarget;
  const rect = el.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return;
  const x = ((event.clientX - rect.left) / rect.width) * 100;
  const y = ((event.clientY - rect.top) / rect.height) * 100;
  el.style.setProperty("--spot-x", `${x.toFixed(1)}%`);
  el.style.setProperty("--spot-y", `${y.toFixed(1)}%`);
}
