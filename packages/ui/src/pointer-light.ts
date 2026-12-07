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

let pointerLightInstalled = false;

/**
 * Installs a single passive delegated `pointermove` listener on `document` so
 * every enabled `<button>` across the app updates `--spot-x` and `--spot-y`
 * for `buttonSpotlight` at display refresh rate with zero React re-renders.
 */
export function installButtonPointerLight(): void {
  if (pointerLightInstalled || typeof document === "undefined") return;
  pointerLightInstalled = true;
  document.addEventListener(
    "pointermove",
    (event) => {
      const target = event.target;
      if (!(target instanceof Element)) return;
      const button = target.closest("button");
      if (!button || button.disabled) return;
      const rect = button.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const x = ((event.clientX - rect.left) / rect.width) * 100;
      const y = ((event.clientY - rect.top) / rect.height) * 100;
      button.style.setProperty("--spot-x", `${x.toFixed(1)}%`);
      button.style.setProperty("--spot-y", `${y.toFixed(1)}%`);
    },
    { passive: true },
  );
}
