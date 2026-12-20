import { useId, useLayoutEffect, useRef, type RefObject } from "react";
import * as s from "./overlays.css";

export const pointer = { base: 14, depth: 6, gap: 5, corner: 9 } as const;

/**
 * Trace the pointed edge as one continuous outline with gently curved shoulders
 * so the divot reads as sculpted directly out of the surface with no seam.
 */
function outline(
  box: DOMRect,
  marker: DOMRect | undefined,
  side: string | undefined,
) {
  const halfStroke = 0.5,
    right = box.width - halfStroke,
    bottom = box.height - halfStroke;
  const r = Math.min(pointer.corner, right / 2, bottom / 2),
    half = pointer.base / 2,
    depth = pointer.depth,
    neck = 3;
  const bounded = (center: number, length: number) =>
    Math.max(r + half, Math.min(length - r - half, center));
  const x = marker
    ? bounded(marker.x + marker.width / 2 - box.x, box.width)
    : 0;
  const y = marker
    ? bounded(marker.y + marker.height / 2 - box.y, box.height)
    : 0;
  return [
    `M ${halfStroke + r} ${halfStroke}`,
    side === "bottom" && marker
      ? `H ${x - half} c ${neck} 0 ${half - 1.5} ${-depth} ${half} ${-depth} c 1.5 0 ${half - neck} ${depth} ${half} ${depth}`
      : "",
    `H ${right - r} q ${r} 0 ${r} ${r}`,
    side === "left" && marker
      ? `V ${y - half} c 0 ${neck} ${depth} ${half - 1.5} ${depth} ${half} c 0 1.5 ${-depth} ${half - neck} ${-depth} ${half}`
      : "",
    `V ${bottom - r} q 0 ${r} ${-r} ${r}`,
    side === "top" && marker
      ? `H ${x + half} c ${-neck} 0 ${-(half - 1.5)} ${depth} ${-half} ${depth} c -1.5 0 ${-(half - neck)} ${-depth} ${-half} ${-depth}`
      : "",
    `H ${halfStroke + r} q ${-r} 0 ${-r} ${-r}`,
    side === "right" && marker
      ? `V ${y + half} c 0 ${-neck} ${-depth} ${-(half - 1.5)} ${-depth} ${-half} c 0 -1.5 ${depth} ${-(half - neck)} ${depth} ${-half}`
      : "",
    `V ${halfStroke + r} q 0 ${-r} ${r} ${-r} Z`,
  ].join(" ");
}

/** Radix or Floating UI places the invisible marker. A single filled path owns both the face and its edge. */
export function OverlayFrame({
  marker,
  variant = "menu",
}: {
  marker: RefObject<SVGSVGElement | null>;
  variant?: "menu" | "tooltip";
}) {
  const path = useRef<SVGPathElement>(null),
    gradient = useId();
  useLayoutEffect(() => {
    const edge = path.current,
      svg = edge?.ownerSVGElement,
      panel = svg?.parentElement;
    if (!edge || !svg || !panel) return;
    const anchor = marker.current;
    const draw = () => {
      const bounds = svg.getBoundingClientRect();
      if (!bounds.width || !bounds.height) return;
      const point =
        anchor && getComputedStyle(anchor).visibility !== "hidden"
          ? anchor.getBoundingClientRect()
          : undefined;
      edge.setAttribute("d", outline(bounds, point, panel.dataset.side));
    };
    const size = new ResizeObserver(draw);
    size.observe(svg);
    const placement = new MutationObserver(draw);
    placement.observe(panel, {
      attributes: true,
      attributeFilter: ["data-side"],
    });
    if (anchor) {
      placement.observe(anchor, {
        attributes: true,
        attributeFilter: ["style"],
      });
      if (anchor.parentElement && anchor.parentElement !== panel)
        placement.observe(anchor.parentElement, {
          attributes: true,
          attributeFilter: ["style"],
        });
    }
    draw();
    return () => {
      size.disconnect();
      placement.disconnect();
    };
  }, [marker]);
  const isTooltip = variant === "tooltip";
  return (
    <svg
      aria-hidden="true"
      focusable="false"
      className={isTooltip ? s.tipFrame : s.frame}
    >
      <defs>
        <linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
          {isTooltip ? (
            <>
              <stop offset="0%" stopColor="rgba(22, 27, 38, 0.97)" />
              <stop offset="100%" stopColor="rgba(13, 17, 25, 0.98)" />
            </>
          ) : (
            <>
              <stop stopColor="#232a2c" />
              <stop offset=".44" stopColor="#141c20" />
              <stop offset="1" stopColor="#181c1e" />
            </>
          )}
        </linearGradient>
      </defs>
      <path
        ref={path}
        fill={`url(#${gradient})`}
        stroke={isTooltip ? "rgba(230, 205, 150, 0.32)" : "#a99d88"}
        strokeWidth="1"
        strokeLinejoin="round"
      />
    </svg>
  );
}
