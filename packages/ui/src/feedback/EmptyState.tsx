import { useEffect, useRef, type PointerEvent, type ReactNode } from "react";
import { motion } from "motion/react";
import { Handshake, Swords, Tag, Trophy, UserRound } from "../icons";
import { controlMotion } from "../control-motion";
import { useAllowsControlMotion } from "../useAllowsControlMotion";
import { DefaultButtonEmphasisContext } from "../button/button-emphasis-context";
import * as s from "./feedback.css";

export type EmptyStateIllustration =
  | "loupe"
  | "search"
  | "players"
  | "conversation"
  | "ranked"
  | "tables"
  | "updates"
  | "market"
  | "trade"
  | "predictions"
  | "packs"
  | "prizes"
  | "cube";

export type EmptyStateProps =
  | {
      treatment: "quiet" | "contained";
      title: string;
      action?: never;
      illustration?: never;
    }
  | {
      treatment?: "plain" | "panel";
      title: string;
      action?: ReactNode;
      /** Optional empty-state artwork variant. Defaults to the optical loupe. */
      illustration?: EmptyStateIllustration;
      /** Compact sizing for nested trays and modal wells. */
      size?: "default" | "compact";
    };

const REST_X = 20;
const REST_Y = 12;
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

const POINTER_CONFIGS: Record<
  EmptyStateIllustration,
  {
    restX: number;
    restY: number;
    maxX: number;
    maxY: number;
    maxRot: number;
    varPrefix: string;
  }
> = {
  loupe: {
    restX: REST_X,
    restY: REST_Y,
    maxX: MAX_X,
    maxY: MAX_Y,
    maxRot: 8,
    varPrefix: "loupe",
  },
  search: {
    restX: SEARCH_REST_X,
    restY: SEARCH_REST_Y,
    maxX: SEARCH_MAX_X,
    maxY: SEARCH_MAX_Y,
    maxRot: 3.5,
    varPrefix: "search",
  },
  players: {
    restX: REST_X,
    restY: REST_Y,
    maxX: MAX_X,
    maxY: MAX_Y,
    maxRot: 8,
    varPrefix: "players",
  },
  conversation: {
    restX: 18,
    restY: 16,
    maxX: 14,
    maxY: 10,
    maxRot: 5,
    varPrefix: "conv",
  },
  ranked: {
    restX: 20,
    restY: 12,
    maxX: 18,
    maxY: 14,
    maxRot: 7,
    varPrefix: "ranked",
  },
  tables: {
    restX: 28,
    restY: 16,
    maxX: 16,
    maxY: 12,
    maxRot: 7,
    varPrefix: "tables",
  },
  updates: {
    restX: 34,
    restY: -10,
    maxX: 14,
    maxY: 12,
    maxRot: 9,
    varPrefix: "updates",
  },
  market: {
    restX: 26,
    restY: 14,
    maxX: 16,
    maxY: 12,
    maxRot: 7,
    varPrefix: "market",
  },
  trade: {
    restX: 26,
    restY: 14,
    maxX: 16,
    maxY: 12,
    maxRot: 7,
    varPrefix: "market",
  },
  predictions: {
    restX: 16,
    restY: 24,
    maxX: 14,
    maxY: 10,
    maxRot: 4.5,
    varPrefix: "pred",
  },
  packs: {
    restX: 0,
    restY: 0,
    maxX: 0,
    maxY: 0,
    maxRot: 0,
    varPrefix: "packs",
  },
  prizes: {
    restX: 0,
    restY: 0,
    maxX: 0,
    maxY: 0,
    maxRot: 0,
    varPrefix: "prizes",
  },
  cube: {
    restX: 0,
    restY: 0,
    maxX: 0,
    maxY: 0,
    maxRot: 0,
    varPrefix: "cube",
  },
};

/** Successful empty list or group. The owner supplies the scoped message and optional action. */
export function EmptyState({
  title,
  action,
  treatment = "plain",
  illustration = "loupe",
  ...rest
}: EmptyStateProps) {
  const size = "size" in rest ? (rest.size ?? "default") : "default";
  const isCompact = size === "compact";
  const animate = useAllowsControlMotion();
  const showVisual = treatment === "plain" || treatment === "panel";
  const pointer = usePointerFollow(
    animate && showVisual,
    POINTER_CONFIGS[illustration],
  );

  const isImprinted =
    illustration === "packs" ||
    illustration === "prizes" ||
    illustration === "cube";
  const visualNode = showVisual ? (
    illustration === "packs" ? (
      <div
        className={isCompact ? s.imprintedSealCompact : s.imprintedSeal}
        aria-hidden="true"
      >
        <svg
          width={isCompact ? 24 : 30}
          height={isCompact ? 24 : 30}
          viewBox="0 0 28 28"
          fill="none"
          xmlns="http://www.w3.org/2000/svg"
        >
          {/* Crimped foil booster pack silhouette */}
          <path
            d="M7.5 3.5L9.2 5L11 3.5L12.8 5L14 3.5L15.2 5L17 3.5L18.8 5L20.5 3.5V24.5L18.8 23L17 24.5L15.2 23L14 24.5L12.8 23L11 24.5L9.2 23L7.5 24.5V3.5Z"
            stroke="currentColor"
            strokeWidth="1.45"
            strokeLinejoin="round"
            fill="currentColor"
            fillOpacity="0.08"
          />
          <line
            x1="8.2"
            y1="7.5"
            x2="19.8"
            y2="7.5"
            stroke="currentColor"
            strokeWidth="1.1"
            strokeOpacity="0.55"
          />
          <line
            x1="8.2"
            y1="20.5"
            x2="19.8"
            y2="20.5"
            stroke="currentColor"
            strokeWidth="1.1"
            strokeOpacity="0.55"
          />
          {/* Engraved 4-point arcane spark */}
          <path
            d="M14 10.2L15.1 12.9L17.8 14L15.1 15.1L14 17.8L12.9 15.1L10.2 14L12.9 12.9L14 10.2Z"
            fill="currentColor"
            fillOpacity="0.82"
          />
        </svg>
      </div>
    ) : illustration === "prizes" ? (
      <div
        className={isCompact ? s.imprintedSealCompact : s.imprintedSeal}
        aria-hidden="true"
      >
        <svg
          width={isCompact ? 24 : 30}
          height={isCompact ? 24 : 30}
          viewBox="0 0 28 28"
          fill="none"
          xmlns="http://www.w3.org/2000/svg"
        >
          {/* Floating crest spark */}
          <path
            d="M14 3.4L14.7 5.1L16.4 5.8L14.7 6.5L14 8.2L13.3 6.5L11.6 5.8L13.3 5.1L14 3.4Z"
            fill="currentColor"
            fillOpacity="0.82"
          />
          {/* Ceremonial prize chalice */}
          <path
            d="M9 10H19V13.2C19 16 16.8 18.2 14 18.2C11.2 18.2 9 16 9 13.2V10Z"
            stroke="currentColor"
            strokeWidth="1.45"
            strokeLinejoin="round"
            fill="currentColor"
            fillOpacity="0.09"
          />
          <path
            d="M9 11.2H6.8C6.8 13.8 7.7 15.4 9.5 15.8M19 11.2H21.2C21.2 13.8 20.3 15.4 18.5 15.8"
            stroke="currentColor"
            strokeWidth="1.35"
            strokeLinecap="round"
          />
          <path
            d="M14 18.2V22.2M10.5 22.8H17.5"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
          />
        </svg>
      </div>
    ) : illustration === "cube" ? (
      <div
        className={isCompact ? s.imprintedSealCompact : s.imprintedSeal}
        aria-hidden="true"
      >
        <svg
          width={isCompact ? 24 : 30}
          height={isCompact ? 24 : 30}
          viewBox="0 0 28 28"
          fill="none"
          xmlns="http://www.w3.org/2000/svg"
        >
          {/* Isometric cube outer hexagon */}
          <path
            d="M14 3.6L23 8.8V19.2L14 24.4L5 19.2V8.8L14 3.6Z"
            stroke="currentColor"
            strokeWidth="1.45"
            strokeLinejoin="round"
            fill="currentColor"
            fillOpacity="0.08"
          />
          {/* Top face subtle sheen */}
          <path
            d="M14 3.6L23 8.8L14 14L5 8.8L14 3.6Z"
            fill="currentColor"
            fillOpacity="0.09"
          />
          {/* Inner isometric edges */}
          <path
            d="M5 8.8L14 14L23 8.8M14 14V24.4"
            stroke="currentColor"
            strokeWidth="1.35"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          {/* Engraved center spark on top face */}
          <path
            d="M14 6.6L14.8 8.1L16.3 8.8L14.8 9.5L14 11L13.2 9.5L11.7 8.8L13.2 8.1L14 6.6Z"
            fill="currentColor"
            fillOpacity="0.78"
          />
        </svg>
      </div>
    ) : illustration === "search" ? (
          <div
            className={s.searchStage}
            aria-hidden="true"
            onPointerMove={pointer.onPointerMove}
            onPointerLeave={pointer.onPointerLeave}
          >
            <span className={s.searchCardLeft} />
            <span className={s.searchCardRight} />
            <span className={s.searchCardCenter}>
              <span className={s.searchCardArt} />
              <span className={s.searchCardLine} />
              <span className={s.searchCardLineShort} />
            </span>
            <div ref={pointer.ref} className={s.searchPill}>
              <span className={s.searchPillIcon} />
              <span className={s.searchPillBars}>
                <span className={s.searchPillBar} />
                <span className={s.searchPillBarShort} />
              </span>
            </div>
          </div>
        ) : illustration === "players" ? (
          <div
            className={s.playersStage}
            aria-hidden="true"
            onPointerMove={pointer.onPointerMove}
            onPointerLeave={pointer.onPointerLeave}
          >
            <span className={s.playersCardBack} />
            <span className={s.playersCardFront}>
              <span className={s.playersAvatar}>
                <UserRound size={18} className={s.playersAvatarIcon} />
              </span>
              <span className={s.loupeCardLine} />
              <span className={s.loupeCardLineShort} />
            </span>
            <div ref={pointer.ref} className={s.playersGlass}>
              <div className={s.loupeLens} />
              <span className={s.loupeHandle} />
            </div>
          </div>
        ) : illustration === "conversation" ? (
          <div
            className={s.convStage}
            aria-hidden="true"
            onPointerMove={pointer.onPointerMove}
            onPointerLeave={pointer.onPointerLeave}
          >
            <span className={s.convBubbleBack}>
              <span className={s.loupeCardLine} />
              <span className={s.loupeCardLineShort} />
            </span>
            <div ref={pointer.ref} className={s.convBubbleFront}>
              <span className={s.convDot} />
              <span className={s.convDotMuted} />
              <span className={s.convDot} />
            </div>
          </div>
        ) : illustration === "ranked" ? (
          <div
            className={s.rankedStage}
            aria-hidden="true"
            onPointerMove={pointer.onPointerMove}
            onPointerLeave={pointer.onPointerLeave}
          >
            <span className={s.rankedCardBack} />
            <span className={s.rankedCardFront}>
              <span className={s.loupeCardArt} />
              <span className={s.loupeCardLine} />
              <span className={s.loupeCardLineShort} />
            </span>
            <div ref={pointer.ref} className={s.rankedMedallion}>
              <Trophy
                size={21}
                className={s.rankedTrophyIcon}
                aria-hidden="true"
              />
            </div>
          </div>
        ) : illustration === "tables" ? (
          <div
            className={s.tablesStage}
            aria-hidden="true"
            onPointerMove={pointer.onPointerMove}
            onPointerLeave={pointer.onPointerLeave}
          >
            <span className={s.tablesSeatTopLeft} />
            <span className={s.tablesSeatTopRight} />
            <span className={s.tablesSeatBottomLeft} />
            <span className={s.tablesSeatBottomRight} />
            <span className={s.tablesMat}>
              <span className={s.tablesMatZoneRow}>
                <span className={s.tablesMatSlot} />
                <span className={s.tablesMatSlot} />
              </span>
              <span className={s.tablesMatDivider} />
              <span className={s.tablesMatZoneRow}>
                <span className={s.tablesMatSlot} />
                <span className={s.tablesMatSlot} />
              </span>
            </span>
            <div ref={pointer.ref} className={s.tablesMedallion}>
              <Swords
                size={20}
                className={s.tablesSwordsIcon}
                aria-hidden="true"
              />
            </div>
          </div>
        ) : illustration === "updates" ? (
          <div
            className={s.updatesStage}
            aria-hidden="true"
            onPointerMove={pointer.onPointerMove}
            onPointerLeave={pointer.onPointerLeave}
          >
            <span className={s.updatesCardBack}>
              <span className={s.updatesAvatarDot} />
              <span className={s.updatesLines}>
                <span className={s.loupeCardLine} />
                <span className={s.loupeCardLineShort} />
              </span>
            </span>
            <span className={s.updatesCardFront}>
              <span className={s.updatesAvatarDot} />
              <span className={s.updatesLines}>
                <span className={s.loupeCardLine} />
                <span className={s.loupeCardLineShort} />
              </span>
            </span>
            <div ref={pointer.ref} className={s.updatesBell}>
              <span className={s.updatesBellDome} />
            </div>
          </div>
        ) : illustration === "market" || illustration === "trade" ? (
          <div
            className={s.marketStage}
            aria-hidden="true"
            onPointerMove={pointer.onPointerMove}
            onPointerLeave={pointer.onPointerLeave}
          >
            <span className={s.marketSlipBack} />
            <span className={s.marketSlipFront}>
              <span className={s.loupeCardLine} />
              <span className={s.loupeCardLineShort} />
            </span>
            <div ref={pointer.ref} className={s.marketCoin}>
              {illustration === "trade" ? (
                <Handshake
                  size={18}
                  className={s.marketTagIcon}
                  aria-hidden="true"
                />
              ) : (
                <Tag
                  size={18}
                  className={s.marketTagIcon}
                  aria-hidden="true"
                />
              )}
            </div>
          </div>
        ) : illustration === "predictions" ? (
          <div
            className={s.predStage}
            aria-hidden="true"
            onPointerMove={pointer.onPointerMove}
            onPointerLeave={pointer.onPointerLeave}
          >
            <span className={s.predCard}>
              <span className={s.predBar} style={{ height: "28%" }} />
              <span className={s.predBar} style={{ height: "48%" }} />
              <span className={s.predBar} style={{ height: "40%" }} />
              <span className={s.predBarAccent} style={{ height: "78%" }} />
            </span>
            <div ref={pointer.ref} className={s.predPill}>
              <span className={s.predDotYes} />
              <span className={s.predPillDivider} />
              <span className={s.predDotNo} />
            </div>
          </div>
        ) : (
          <div
            className={s.loupeStage}
            aria-hidden="true"
            onPointerMove={pointer.onPointerMove}
            onPointerLeave={pointer.onPointerLeave}
          >
            <span className={s.loupeCardBack} />
            <span className={s.loupeCardFront}>
              <span className={s.loupeCardArt} />
              <span className={s.loupeCardLine} />
              <span className={s.loupeCardLineShort} />
            </span>
            <div ref={pointer.ref} className={s.loupeGlass}>
              <div className={s.loupeLens} />
              <span className={s.loupeHandle} />
            </div>
          </div>
        )
  ) : null;

  return (
    <motion.div
      className={[
        s.theme,
        s.empty,
        treatment === "panel" ? s.panel : "",
        isCompact ? s.emptyCompact : "",
      ]
        .filter(Boolean)
        .join(" ")}
      initial={animate ? { opacity: 0.6, y: 3 } : false}
      animate={{ opacity: 1, y: 0 }}
      transition={{
        duration: animate ? controlMotion.settle : 0,
        ease: controlMotion.ease,
      }}
    >
      {visualNode &&
        (isCompact && !isImprinted ? (
          <div className={s.compactStageWrap}>{visualNode}</div>
        ) : (
          visualNode
        ))}
      <p
        className={
          treatment === "contained"
            ? s.contained
            : treatment === "quiet"
              ? s.quiet
              : isCompact
                ? s.titleCompact
                : s.title
        }
      >
        {title}
      </p>
      {action && (
        <DefaultButtonEmphasisContext.Provider value="tertiary">
          <div className={s.emptyAction}>{action}</div>
        </DefaultButtonEmphasisContext.Provider>
      )}
    </motion.div>
  );
}
