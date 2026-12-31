import { useEffect, useId, useRef, useState, type ReactElement, type ReactNode } from "react";
import { createPortal } from "react-dom";
import NumberFlow from "@number-flow/react";
import { AnimatePresence, motion } from "motion/react";
import { useAllowsControlMotion } from "@spellwake/ui";
import { Check, RefreshCw } from "@spellwake/ui/icons";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import * as s from "./astrolabe-medallion.css";

export type AstrolabeState = "completed" | "active" | "locked";

export interface AstrolabeMedallionProps {
  /** Icon crest or Scryfall mana pips rendered at the top of the dial face. */
  crest: ReactNode;
  /** Concise objective text displayed beneath the progress readout. */
  objective: string;
  progress: number;
  target: number;
  rewardCoins: number;
  state: AstrolabeState;
  /** High-tier styling (e.g. 750-coin Daily Quests). */
  tier?: "standard" | "high" | undefined;
  /** Dial footprint: `"compact"` (148px Daily Quests) or `"milestone"` (184px League Milestones). */
  size?: "compact" | "milestone" | undefined;
  /** Shows a pulsing golden ambient halo behind the active medallion. */
  showHalo?: boolean | undefined;
  /** Optional stagger index for radial ring intro animation. */
  animationIndex?: number | undefined;
  /** Optional phoenix burn/rebirth phase for Daily Quest swaps. */
  phoenixPhase?: string | undefined;
  /** Optional overlay rendered inside the dial (e.g. PhoenixSwapCanvas). */
  overlay?: ReactNode | undefined;
  /** Forces the golden completion burst animation (also triggers automatically on active -> completed). */
  celebrating?: boolean | undefined;
  /** Optional swap button (Daily Quests only). */
  onSwap?: (() => void) | undefined;
  swapDisabled?: boolean | undefined;
  swapLabel?: string | undefined;
}

const RING_RADIUS = 66;
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;

/**
 * Shared Celestial Brass Astrolabe Medallion used by both Daily Quests and
 * League Milestones. Multi-count objectives (`target > 1`) display a large
 * `progress / target` readout above the label with a golden radial ring;
 * one-off feats (`target === 1`) omit `0 / 1` so the objective breathes cleanly.
 */
export function AstrolabeMedallion({
  crest,
  objective,
  progress,
  target,
  rewardCoins,
  state,
  tier = "standard",
  size = "compact",
  showHalo = false,
  animationIndex = 0,
  phoenixPhase,
  overlay,
  celebrating = false,
  onSwap,
  swapDisabled = false,
  swapLabel,
}: AstrolabeMedallionProps): ReactElement {
  const animate = useAllowsControlMotion();
  const gradId = useId();
  const isCompleted = state === "completed";
  const isOneOff = target <= 1;
  const isVeryDense = size === "milestone" && objective.length > 82;
  const isDense = !isVeryDense && objective.length > 52;
  const showReadoutPopover = size === "milestone" && objective.length > 62;
  const dialRef = useRef<HTMLDivElement | null>(null);
  const [popoverPos, setPopoverPos] = useState<{
    left: number;
    top: number;
  } | null>(null);

  const openPopover = () => {
    if (!showReadoutPopover || !dialRef.current) return;
    const rect = dialRef.current.getBoundingClientRect();
    const clampedLeft = Math.min(
      Math.max(rect.left + rect.width / 2, 160),
      window.innerWidth - 160,
    );
    setPopoverPos({
      left: clampedLeft,
      top: Math.max(12, rect.top - 10),
    });
  };
  const closePopover = () => setPopoverPos(null);

  const prevStateRef = useRef<AstrolabeState>(state);
  const [burstKey, setBurstKey] = useState(0);

  useEffect(() => {
    const justCompleted =
      prevStateRef.current !== "completed" && state === "completed";
    prevStateRef.current = state;
    if (justCompleted || celebrating) {
      setBurstKey((k) => k + 1);
    }
  }, [state, celebrating]);

  const ringFraction = isCompleted
    ? 1
    : state === "active" && !isOneOff
      ? Math.min(1, progress / Math.max(1, target))
      : 0;
  const targetOffset = RING_CIRCUMFERENCE * (1 - ringFraction);

  return (
    <motion.div
      className={s.root}
      data-size={size}
      animate={
        burstKey > 0 && animate
          ? { scale: [1, 1.08, 1] }
          : { scale: 1 }
      }
      transition={{ duration: 0.52, ease: [0.22, 1, 0.36, 1] }}
    >
      {showHalo && state === "active" ? (
        <div className={s.halo} aria-hidden="true" />
      ) : null}

      {burstKey > 0 && animate ? (
        <div key={burstKey} className={s.burstRing} aria-hidden="true" />
      ) : null}

      <div
        ref={dialRef}
        className={s.dial}
        data-state={state}
        data-tier={tier}
        data-size={size}
        data-phoenix={phoenixPhase}
        role="progressbar"
        tabIndex={showReadoutPopover ? 0 : undefined}
        title={showReadoutPopover ? undefined : objective}
        aria-label={
          isOneOff
            ? `${objective} (${rewardCoins} coins)`
            : `${objective} (${progress} of ${target}, ${rewardCoins} coins)`
        }
        aria-valuemin={0}
        aria-valuemax={target}
        aria-valuenow={progress}
        onPointerEnter={showReadoutPopover ? openPopover : undefined}
        onPointerLeave={showReadoutPopover ? closePopover : undefined}
        onFocus={showReadoutPopover ? openPopover : undefined}
        onBlur={showReadoutPopover ? closePopover : undefined}
      >
        {overlay}

        {burstKey > 0 && animate ? (
          <div key={`shimmer-${burstKey}`} className={s.shimmerClip} aria-hidden="true">
            <div className={s.shimmerBeam} />
          </div>
        ) : null}

        <svg className={s.ringSvg} viewBox="0 0 148 148" aria-hidden="true">
          <defs>
            <linearGradient id={gradId} x1="0%" y1="0%" x2="100%" y2="100%">
              <stop offset="0%" stopColor="#fff4d0" />
              <stop offset="50%" stopColor="#e8c274" />
              <stop offset="100%" stopColor="#b98a3b" />
            </linearGradient>
          </defs>
          <circle
            className={s.ringTrack}
            cx="74"
            cy="74"
            r={RING_RADIUS}
            fill="none"
          />
          {ringFraction > 0 ? (
            <motion.circle
              className={s.ringFill}
              cx="74"
              cy="74"
              r={RING_RADIUS}
              fill="none"
              stroke={`url(#${gradId})`}
              strokeDasharray={RING_CIRCUMFERENCE}
              initial={
                animate ? { strokeDashoffset: RING_CIRCUMFERENCE } : false
              }
              animate={{ strokeDashoffset: targetOffset }}
              transition={{
                duration: animate ? 0.72 : 0,
                ease: [0.22, 1, 0.36, 1],
                delay: animationIndex * 0.05 + 0.06,
              }}
            />
          ) : null}
        </svg>

        <div className={s.face}>
          <span className={s.crest} data-state={state} aria-hidden="true">
            {crest}
          </span>

          {isCompleted ? (
            <span className={s.valueRow} data-state={state}>
              <motion.span
                initial={animate ? { scale: 0.4, opacity: 0 } : false}
                animate={{ scale: 1, opacity: 1 }}
                transition={{ duration: 0.32, ease: [0.22, 1, 0.36, 1] }}
                style={{ display: "inline-flex" }}
              >
                <Check aria-hidden="true" className={s.checkIcon} />
              </motion.span>
            </span>
          ) : !isOneOff ? (
            <span className={s.valueRow} data-state={state}>
              <span className={s.valueCurrent}>
                <NumberFlow value={progress} />
              </span>
              <span className={s.valueSlash}>/</span>
              <span className={s.valueTarget}>{target}</span>
            </span>
          ) : null}

          <p
            className={s.objective}
            data-state={state}
            data-size={size}
            data-one-off={isOneOff && !isCompleted ? "true" : undefined}
            data-dense={isDense ? "true" : undefined}
            data-very-dense={isVeryDense ? "true" : undefined}
          >
            {objective}
          </p>
        </div>

        <AnimatePresence>
          {!isCompleted ? (
            <motion.span
              key="coin-pill"
              className={s.coinPill}
              data-state={state}
              data-tier={tier}
              aria-label={`${rewardCoins} coins reward`}
              initial={false}
              exit={
                animate
                  ? {
                      opacity: 0,
                      scale: 0.65,
                      y: 4,
                      transition: { duration: 0.28, ease: [0.22, 1, 0.36, 1] },
                    }
                  : { opacity: 0 }
              }
            >
              <img src={COIN_ICON_SRC} alt="" className={s.coinIcon} aria-hidden="true" />
              <span>{rewardCoins.toLocaleString()}</span>
            </motion.span>
          ) : null}
        </AnimatePresence>

        {onSwap && !isCompleted ? (
          <button
            type="button"
            className={s.swap}
            aria-label={swapLabel ?? `Swap "${objective}" for another quest`}
            title="Swap quest"
            disabled={swapDisabled}
            onClick={onSwap}
          >
            <RefreshCw aria-hidden="true" />
          </button>
        ) : null}
      </div>

      {popoverPos && typeof document !== "undefined"
        ? createPortal(
            <div
              className={s.readoutPopover}
              role="tooltip"
              style={{ left: `${popoverPos.left}px`, top: `${popoverPos.top}px` }}
            >
              {objective}
            </div>,
            document.body,
          )
        : null}
    </motion.div>
  );
}
