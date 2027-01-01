import { useLayoutEffect, useState, type RefObject } from "react";
import { stackVisibleBand } from "../../match/stack-layout";

/** Where a named card or portrait sits, measured from an overlay's corner. */
export interface AnchorRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}
export interface Anchors {
  rects: ReadonlyMap<string, AnchorRect>;
  /** The overlay's own size. */
  width: number;
  height: number;
}
const NONE: Anchors = { rects: new Map(), width: 0, height: 0 };

const same = (a: Anchors, b: Anchors): boolean => {
  if (a.width !== b.width || a.height !== b.height) return false;
  if (a.rects.size !== b.rects.size) return false;
  for (const [name, rect] of a.rects) {
    const other = b.rects.get(name);
    if (
      !other ||
      Math.abs(other.left - rect.left) > 0.2 ||
      Math.abs(other.top - rect.top) > 0.2 ||
      Math.abs(other.width - rect.width) > 0.2 ||
      Math.abs(other.height - rect.height) > 0.2
    )
      return false;
  }
  return true;
};

const anchorListeners = new Set<() => void>();

/** True when at least one overlay is actively tracking projected DOM anchors. */
export function hasAnchorListeners(): boolean {
  return anchorListeners.size > 0;
}

/**
 * Subscribe to 3D scene anchor projection updates. Returns an unsubscribe cleanup.
 */
export function subscribeAnchorsChanged(listener: () => void): () => void {
  anchorListeners.add(listener);
  return () => {
    anchorListeners.delete(listener);
  };
}

/**
 * Notify all active `useAnchors` hooks immediately after the 3D scene projects
 * updated card or seat-plate DOM rectangles so lines and damage pills lock onto
 * every moving 3D card on the exact same frame with zero lag or drift.
 */
export function notifyAnchorsChanged(): void {
  for (const listener of anchorListeners) {
    listener();
  }
}

/**
 * Follows the elements named by `data-anchor` (`card:<handle>`,
 * `seat:<seatId>`, or `seat-board:<seatId>`), and the pile's own items
 * (`stack:<handle>`), so every line or control stays dynamically attached to
 * the actual 3D card, portrait, or spell wherever the camera moves.
 */
export function useAnchors(
  root: RefObject<Element | null>,
  names: readonly string[],
  /** Changes whenever the cards may have moved. */
  follow: unknown,
): Anchors {
  const [anchors, setAnchors] = useState<Anchors>(NONE);
  const wanted = names.join("|");
  useLayoutEffect(() => {
    const element = root.current;
    if (!element || !wanted) {
      setAnchors((current) => (current.rects.size === 0 ? current : NONE));
      return;
    }
    let frame = 0;
    let settled = 0;
    let frames = 0;
    let latest = NONE;
    let activeTransitions = 0;
    const observedNodes = new Set<Element>();
    const ro =
      typeof ResizeObserver !== "undefined" ? new ResizeObserver(() => measureOnce()) : null;
    ro?.observe(element);
    observedNodes.add(element);

    const measureOnce = () => {
      const origin = element.getBoundingClientRect();
      const rects = new Map<string, AnchorRect>();
      for (const name of wanted ? wanted.split("|") : []) {
        // `frame:<part>` names a part of the screen's own frame instead,
        // and `stack:<handle>` a spell or ability in the pile.
        const node = document.querySelector<HTMLElement>(
          name.startsWith("frame:")
            ? `[data-frame="${CSS.escape(name.slice(6))}"]`
            : name.startsWith("stack:")
              ? `[data-physical-stack] [data-item="${CSS.escape(name.slice(6))}"]`
              : `[data-anchor="${CSS.escape(name)}"]`,
        );
        if (node && ro && !observedNodes.has(node)) {
          ro.observe(node);
          observedNodes.add(node);
        }
        const rect = node?.getBoundingClientRect();
        if (!rect || rect.width === 0) continue;
        let { top, bottom } = rect;
        if (name.startsWith("stack:")) {
          const next = node?.nextElementSibling;
          const band = stackVisibleBand(
            rect,
            next?.hasAttribute("data-item") ? next.getBoundingClientRect().top : undefined,
            node?.closest("[data-scrollable]")?.getBoundingClientRect(),
          );
          if (!band) continue;
          ({ top, bottom } = band);
        }
        rects.set(name, {
          left: rect.left - origin.left,
          top: top - origin.top,
          right: rect.right - origin.left,
          bottom: bottom - origin.top,
          width: rect.width,
          height: bottom - top,
        });
      }
      const next = { rects, width: origin.width, height: origin.height };
      settled = same(latest, next) ? settled + 1 : 0;
      latest = next;
      setAnchors((current) => (same(current, next) ? current : next));
    };
    // Event-driven anchor sync: `notifyAnchorsChanged()` pushes updates on every
    // 3D scene projection, `ResizeObserver` tracks the overlay & resolved anchor
    // nodes, and transition/animation listeners follow independent CSS motion
    // only while transitions are actually running.
    const settleBurst = () => {
      measureOnce();
      frames += 1;
      if ((activeTransitions > 0 && frames < 120) || (settled < 2 && frames < 4)) {
        frame = requestAnimationFrame(settleBurst);
      }
    };
    const restart = () => {
      cancelAnimationFrame(frame);
      settled = 0;
      frames = 0;
      settleBurst();
    };
    const onSceneProject = () => {
      if (!wanted) return;
      measureOnce();
    };
    const onMotionStart = () => {
      activeTransitions += 1;
      restart();
    };
    const onMotionEnd = () => {
      activeTransitions = Math.max(0, activeTransitions - 1);
      measureOnce();
    };
    restart();
    anchorListeners.add(onSceneProject);
    window.addEventListener("resize", restart);
    document.addEventListener("scroll", measureOnce, { capture: true, passive: true });
    document.addEventListener("visibilitychange", restart);
    document.addEventListener("transitionrun", onMotionStart, true);
    document.addEventListener("transitionend", onMotionEnd, true);
    document.addEventListener("transitioncancel", onMotionEnd, true);
    document.addEventListener("animationstart", onMotionStart, true);
    document.addEventListener("animationend", onMotionEnd, true);
    document.addEventListener("animationcancel", onMotionEnd, true);
    return () => {
      cancelAnimationFrame(frame);
      ro?.disconnect();
      observedNodes.clear();
      anchorListeners.delete(onSceneProject);
      window.removeEventListener("resize", restart);
      document.removeEventListener("scroll", measureOnce, true);
      document.removeEventListener("visibilitychange", restart);
      document.removeEventListener("transitionrun", onMotionStart, true);
      document.removeEventListener("transitionend", onMotionEnd, true);
      document.removeEventListener("transitioncancel", onMotionEnd, true);
      document.removeEventListener("animationstart", onMotionStart, true);
      document.removeEventListener("animationend", onMotionEnd, true);
      document.removeEventListener("animationcancel", onMotionEnd, true);
    };
  }, [root, wanted, follow]);
  return anchors;
}
