import { useEffect, useRef, type PointerEvent, type ReactNode } from "react";
import { motion } from "motion/react";
import { controlMotion } from "../control-motion";
import { useAllowsControlMotion } from "../useAllowsControlMotion";
import * as s from "./feedback.css";

export type EmptyStateIllustration = "loupe" | "search";

export type EmptyStateProps =
  | {
      treatment: "quiet" | "contained";
      title: string;
      description?: never;
      action?: never;
      illustration?: never;
    }
  | {
      treatment?: "plain" | "panel";
      title: string;
      description?: string;
      action?: ReactNode;
      /** Optional empty-state artwork variant. Defaults to the optical loupe. */
      illustration?: EmptyStateIllustration;
    };

const REST_X = 22;
const REST_Y = 13;
const MAX_X = 32;
const MAX_Y = 24;
const LERP = 0.09;

const SEARCH_REST_X = 0;
const SEARCH_REST_Y = 26;
const SEARCH_MAX_X = 14;
const SEARCH_MAX_Y = 9;

/**
 * Interactive pointer-tracked spring for empty-state illustrations.
 * Loosely tracks the pointer with damped inertia on CSS custom properties.
 */
function usePointerFollow(
  enabled: boolean,
  config: {
    restX: number;
    restY: number;
    maxX: number;
    maxY: number;
    maxRot: number;
    varPrefix: string;
  },
) {
  const ref = useRef<HTMLDivElement>(null);
  const targetRef = useRef({ x: config.restX, y: config.restY, rot: 0 });
  const currentRef = useRef({ x: config.restX, y: config.restY, rot: 0 });
  const rafRef = useRef<number | null>(null);

  const tick = () => {
    const cur = currentRef.current;
    const tgt = targetRef.current;
    cur.x += (tgt.x - cur.x) * LERP;
    cur.y += (tgt.y - cur.y) * LERP;
    cur.rot += (tgt.rot - cur.rot) * LERP;

    const el = ref.current;
    if (el) {
      el.style.setProperty(`--${config.varPrefix}-x`, `${cur.x.toFixed(2)}px`);
      el.style.setProperty(`--${config.varPrefix}-y`, `${cur.y.toFixed(2)}px`);
      el.style.setProperty(
        `--${config.varPrefix}-rot`,
        `${cur.rot.toFixed(2)}deg`,
      );
    }

    const settled =
      Math.abs(tgt.x - cur.x) < 0.08 &&
      Math.abs(tgt.y - cur.y) < 0.08 &&
      Math.abs(tgt.rot - cur.rot) < 0.08;
    if (settled) {
      rafRef.current = null;
    } else {
      rafRef.current = window.requestAnimationFrame(tick);
    }
  };

  const kick = () => {
    if (!enabled || rafRef.current !== null) return;
    rafRef.current = window.requestAnimationFrame(tick);
  };

  useEffect(() => {
    return () => {
      if (rafRef.current !== null) {
        window.cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
    };
  }, []);

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (!enabled) return;
    const rect = event.currentTarget.getBoundingClientRect();
    const nx = ((event.clientX - rect.left) / Math.max(1, rect.width) - 0.5) * 2;
    const ny = ((event.clientY - rect.top) / Math.max(1, rect.height) - 0.5) * 2;
    targetRef.current = {
      x:
        config.restX +
        Math.max(-config.maxX, Math.min(config.maxX, nx * config.maxX)),
      y:
        config.restY +
        Math.max(-config.maxY, Math.min(config.maxY, ny * config.maxY)),
      rot: nx * config.maxRot,
    };
    kick();
  };

  const onPointerLeave = () => {
    if (!enabled) return;
    targetRef.current = { x: config.restX, y: config.restY, rot: 0 };
    kick();
  };

  return { ref, onPointerMove, onPointerLeave };
}

/** Successful empty list or group. The owner supplies the scoped message and optional action. */
export function EmptyState({
  title,
  description,
  action,
  treatment = "plain",
  illustration = "loupe",
}: EmptyStateProps) {
  const animate = useAllowsControlMotion();
  const showVisual = treatment === "plain" || treatment === "panel";
  const isSearch = illustration === "search";
  const loupe = usePointerFollow(animate && showVisual && !isSearch, {
    restX: REST_X,
    restY: REST_Y,
    maxX: MAX_X,
    maxY: MAX_Y,
    maxRot: 8,
    varPrefix: "loupe",
  });
  const search = usePointerFollow(animate && showVisual && isSearch, {
    restX: SEARCH_REST_X,
    restY: SEARCH_REST_Y,
    maxX: SEARCH_MAX_X,
    maxY: SEARCH_MAX_Y,
    maxRot: 3.5,
    varPrefix: "search",
  });

  return (
    <motion.div
      className={[s.theme, s.empty, treatment === "panel" ? s.panel : ""].join(
        " ",
      )}
      initial={animate ? { opacity: 0.6, y: 3 } : false}
      animate={{ opacity: 1, y: 0 }}
      transition={{
        duration: animate ? controlMotion.settle : 0,
        ease: controlMotion.ease,
      }}
    >
      {showVisual &&
        (isSearch ? (
          <div
            className={s.searchStage}
            aria-hidden="true"
            onPointerMove={search.onPointerMove}
            onPointerLeave={search.onPointerLeave}
          >
            <span className={s.searchCardLeft} />
            <span className={s.searchCardRight} />
            <span className={s.searchCardCenter}>
              <span className={s.searchCardArt} />
              <span className={s.searchCardLine} />
              <span className={s.searchCardLineShort} />
            </span>
            <div ref={search.ref} className={s.searchPill}>
              <span className={s.searchPillIcon} />
              <span className={s.searchPillBars}>
                <span className={s.searchPillBar} />
                <span className={s.searchPillBarShort} />
              </span>
            </div>
          </div>
        ) : (
          <div
            className={s.loupeStage}
            aria-hidden="true"
            onPointerMove={loupe.onPointerMove}
            onPointerLeave={loupe.onPointerLeave}
          >
            <span className={s.loupeCardBack} />
            <span className={s.loupeCardFront}>
              <span className={s.loupeCardArt} />
              <span className={s.loupeCardLine} />
              <span className={s.loupeCardLineShort} />
            </span>
            <div ref={loupe.ref} className={s.loupeGlass}>
              <div className={s.loupeLens} />
              <span className={s.loupeHandle} />
            </div>
          </div>
        ))}
      <p
        className={
          treatment === "contained"
            ? s.contained
            : treatment === "quiet"
              ? s.quiet
              : s.title
        }
      >
        {title}
      </p>
      {description && <p className={s.description}>{description}</p>}
      {action && <div className={s.emptyAction}>{action}</div>}
    </motion.div>
  );
}
