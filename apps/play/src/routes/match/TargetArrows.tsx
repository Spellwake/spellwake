import { useLayoutEffect, useRef } from "react";
import { useAtomValue } from "jotai";
import { tableInk, usesFlame } from "@spellwake/game-scene";
import { useAllowsControlMotion } from "@spellwake/ui";
import { matchPreferences, readPreferences } from "../../match/table-panels";
import type { CurvedArrowGeom } from "./arrows";
import type { AnchorRect } from "./anchors";
import * as s from "./match-table.css";

export function TargetArrows({
  links,
  cursor,
  stack,
  source,
}: {
  links: readonly { id: string; geom: CurvedArrowGeom }[];
  cursor?: CurvedArrowGeom | null;
  stack?: boolean;
  source?: AnchorRect | undefined;
}) {
  const quality = readPreferences(
    useAtomValue(matchPreferences),
  ).graphicsQuality;
  const animated = usesFlame(quality, !useAllowsControlMotion());
  return (
    <>
      {links.map(({ id, geom }, index) => (
        <TargetArrow
          key={id}
          id={id}
          geom={geom}
          index={index}
          stack={!!stack}
          source={source}
          animated={animated}
        />
      ))}
      {cursor && (
        <TargetArrow
          geom={cursor}
          index={links.length}
          stack={false}
          animated={animated}
        />
      )}
    </>
  );
}

function TargetArrow({
  geom,
  index,
  id,
  stack,
  animated,
  source,
}: {
  geom: CurvedArrowGeom;
  index: number;
  id?: string;
  stack: boolean;
  animated: boolean;
  source?: AnchorRect | undefined;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  // Bound the drawn pixels to the curve and its longest wisp, even on a 4K stage.
  const xs = geom.map((p) => p[0]),
    ys = geom.map((p) => p[1]);
  const left = Math.floor(Math.min(...xs)) - 56,
    top = Math.floor(Math.min(...ys)) - 56;
  const width = Math.ceil(Math.max(...xs)) + 56 - left;
  const height = Math.ceil(Math.max(...ys)) + 56 - top;
  const scale = Math.min(window.devicePixelRatio, 1.5);
  useLayoutEffect(() => {
    const canvas = ref.current;
    const g = canvas?.getContext("2d");
    if (!g || !canvas) return;
    g.save();
    g.setTransform(scale, 0, 0, scale, -left * scale, -top * scale);
    g.clearRect(left, top, width, height);
    // Stack entries overlap in one layer. Cut out only the source so the
    // aimed effect still lands on top of any other card it points to.
    if (source) {
      const mask = new Path2D();
      mask.rect(left, top, width, height);
      mask.rect(source.left, source.top, source.width, source.height);
      g.clip(mask, "evenodd");
    }
    g.lineJoin = g.lineCap = "round";
    g.globalCompositeOperation = "lighter";
    g.globalAlpha = stack ? 0.68 : 1;
    const ink = tableInk(g);
    let frame = 0;
    let previous = -Infinity;
    const tick = (now: number) => {
      if (now - previous >= 30) {
        previous = now;
        g.clearRect(left, top, width, height);
        ink.link(...geom, now * (stack ? 0.00045 : 0.001), index, !animated);
      }
      if (animated) frame = requestAnimationFrame(tick);
    };
    tick(performance.now());
    return () => {
      cancelAnimationFrame(frame);
      g.restore();
    };
  }, [animated, geom, index, stack, scale, left, top, width, height, source]);
  return (
    <canvas
      ref={ref}
      className={s.targetArrows}
      aria-hidden="true"
      width={Math.ceil(width * scale)}
      height={Math.ceil(height * scale)}
      style={{ left, top, width, height }}
      data-cast-cursor-arrow={id === undefined ? "true" : undefined}
      data-cast-link={stack ? undefined : id}
      data-stack-target-arrow={stack ? id : undefined}
    />
  );
}
