import type { PointerEvent, RefObject } from "react";

/** Measure the stationary parent, never the perspective-transformed face. */
export function cardPointer(rect: DOMRect, x: number, y: number) {
  const axis = (offset: number, size: number) =>
    Math.max(-1, Math.min(1, 2 * offset / Math.max(1, size) - 1));
  return { x: axis(x - rect.left, rect.width), y: axis(y - rect.top, rect.height) };
}

export function cardTilt(ref: RefObject<HTMLElement | null>, scale = 1.02) {
  function reset() {
    if (!ref.current) return;
    ref.current.style.transition = "transform 220ms cubic-bezier(0.22, 1, 0.36, 1)";
    ref.current.style.transform = "";
  }
  return {
    onPointerMove(event: PointerEvent<HTMLElement>) {
      const el = ref.current;
      if (!el || (event.pointerType === "touch" && !el.closest("[data-zoom-card]"))) return;
      if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
      const rect = event.currentTarget.getBoundingClientRect();
      const { x, y } = cardPointer(rect, event.clientX, event.clientY);
      el.style.transition = "transform 90ms ease-out";
      el.style.transform = `perspective(1100px) rotateX(${(-y * 7).toFixed(2)}deg) rotateY(${(x * 8).toFixed(2)}deg) scale(${scale})`;
    },
    onPointerLeave: reset,
    onPointerCancel: reset,
  };
}
