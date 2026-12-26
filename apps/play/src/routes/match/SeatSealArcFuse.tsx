import { useEffect, useId, useState, type ReactElement } from "react";
import { AnimatePresence, motion } from "motion/react";
import { useAllowsControlMotion } from "@spellwake/ui";
import { controlMotion } from "@spellwake/ui/motion";
import {
  evaluateSeatTurnClock,
  type SeatTurnClock,
  type TurnClockUrgency,
} from "../../match/seat-turn-clock";
import * as s from "./match-table.css";

interface FusePalette {
  arcHead: string;
  arcMid: string;
  arcTail: string;
  halo: string;
  emberCore: string;
  emberMid: string;
  emberOuter: string;
}

const FUSE_PALETTES: Record<TurnClockUrgency, FusePalette> = {
  gold: {
    arcHead: "#fff6d6",
    arcMid: "#e8be6a",
    arcTail: "#b8822c",
    halo: "#e8b95b",
    emberCore: "#fffdf4",
    emberMid: "#f6c453",
    emberOuter: "rgba(245, 166, 35, 0.56)",
  },
  amber: {
    arcHead: "#fff1c7",
    arcMid: "#f5a623",
    arcTail: "#c86d16",
    halo: "#f59e0b",
    emberCore: "#fff8e6",
    emberMid: "#ff9e2c",
    emberOuter: "rgba(245, 130, 11, 0.72)",
  },
  critical: {
    arcHead: "#ffd8cc",
    arcMid: "#f26444",
    arcTail: "#b91c1c",
    halo: "#ef4444",
    emberCore: "#fff5f2",
    emberMid: "#ff6b4a",
    emberOuter: "rgba(239, 68, 68, 0.80)",
  },
};

const SVG_SIZE = 148;
const SVG_CENTER_X = SVG_SIZE / 2;
const SVG_CENTER_Y = SVG_SIZE / 2 + 1.5;
const RING_RADIUS = 50.5;
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS;
// 280° open-bottom rim arc: starts at bottom-left (130°, beside the life badge),
// sweeps clockwise over the top crown (270°), and ends at bottom-right (50°, beside the pips).
const ARC_START_DEG = 130;
const ARC_SWEEP_DEG = 280;
const ARC_TRACK_LENGTH = (ARC_SWEEP_DEG / 360) * RING_CIRCUMFERENCE;
const ARC_END_RAD = ((ARC_START_DEG + ARC_SWEEP_DEG) * Math.PI) / 180;
const ARC_END_X = SVG_CENTER_X + RING_RADIUS * Math.cos(ARC_END_RAD);
const ARC_END_Y = SVG_CENTER_Y + RING_RADIUS * Math.sin(ARC_END_RAD);

const SPARK_SEEDS = [
  { speed: 0.0019, phase: 0.12, spread: 8.5, tangent: -5.5, size: 1.45 },
  { speed: 0.0025, phase: 0.48, spread: 6.5, tangent: -9.0, size: 1.15 },
  { speed: 0.0022, phase: 0.81, spread: 10.0, tangent: -3.5, size: 0.95 },
] as const;

export interface SeatSealArcFuseProps {
  clock: SeatTurnClock | undefined;
}

/**
 * Portrait Seal Arc Fuse:
 * Luminous left-to-right charge-down arc hugging the 3D portrait seal rim
 * with a live burning ember tip and color-coded urgency (gold -> amber -> crimson).
 */
export function SeatSealArcFuse({
  clock,
}: SeatSealArcFuseProps): ReactElement {
  const animate = useAllowsControlMotion();
  const baseId = useId().replace(/:/g, "");
  const [nowMs, setNowMs] = useState(() => Date.now());

  useEffect(() => {
    if (!clock) return;
    setNowMs(Date.now());
    if (!animate) {
      const timer = window.setInterval(() => setNowMs(Date.now()), 250);
      return () => window.clearInterval(timer);
    }
    let rafId = 0;
    const tick = () => {
      const now = Date.now();
      setNowMs(now);
      if (now < clock.deadlineAtMs + 400) {
        rafId = window.requestAnimationFrame(tick);
      }
    };
    rafId = window.requestAnimationFrame(tick);
    return () => window.cancelAnimationFrame(rafId);
  }, [clock, animate]);

  const frame = clock ? evaluateSeatTurnClock(clock, nowMs) : null;
  const palette = frame ? FUSE_PALETTES[frame.urgency] : FUSE_PALETTES.gold;

  // Left-to-right clockwise burn around the portrait rim:
  // starts at bottom-left (130°), travels up and over the top crown to bottom-right (50°).
  const progress = frame?.progress ?? 0;
  const arcLength = Math.max(0.001, progress * ARC_TRACK_LENGTH);
  const burnedOffset = -(1 - progress) * ARC_TRACK_LENGTH;
  const tipAngle =
    ((ARC_START_DEG + (1 - progress) * ARC_SWEEP_DEG) * Math.PI) / 180;
  const cosTip = Math.cos(tipAngle);
  const sinTip = Math.sin(tipAngle);
  const tipX = SVG_CENTER_X + RING_RADIUS * cosTip;
  const tipY = SVG_CENTER_Y + RING_RADIUS * sinTip;
  const tangentX = -sinTip;
  const tangentY = cosTip;

  const pulseFreq = frame?.urgency === "critical" ? 0.011 : 0.0055;
  const pulse = animate ? 0.5 + 0.5 * Math.sin(nowMs * pulseFreq) : 0.5;
  const bloomRadius = (frame?.urgency === "critical" ? 10.5 : 8.8) + pulse * 3.2;

  const glowFilterId = `sw-fuse-glow-${baseId}`;
  const arcGradId = `sw-fuse-arc-${baseId}`;
  const emberGradId = `sw-fuse-ember-${baseId}`;

  return (
    <AnimatePresence>
      {frame && (
        <motion.span
          key="seat-seal-arc-fuse"
          className={s.seatSealFuseLayer}
          data-urgency={frame.urgency}
          role="timer"
          aria-live="off"
          aria-label={`Turn timer ${frame.label}`}
          initial={animate ? { opacity: 0 } : false}
          animate={{ opacity: 1 }}
          exit={animate ? { opacity: 0 } : { opacity: 0 }}
          transition={{
            duration: animate ? controlMotion.feedback : 0,
            ease: controlMotion.ease,
          }}
        >
          <svg
            className={s.seatSealFuseSvg}
            viewBox={`0 0 ${SVG_SIZE} ${SVG_SIZE}`}
            aria-hidden="true"
          >
            <defs>
              <filter
                id={glowFilterId}
                x="-35%"
                y="-35%"
                width="170%"
                height="170%"
              >
                <feGaussianBlur stdDeviation="3.1" result="blur" />
              </filter>
              <linearGradient
                id={arcGradId}
                gradientUnits="userSpaceOnUse"
                x1={tipX}
                y1={tipY}
                x2={ARC_END_X}
                y2={ARC_END_Y}
              >
                <stop offset="0%" stopColor={palette.arcHead} />
                <stop offset="48%" stopColor={palette.arcMid} />
                <stop offset="100%" stopColor={palette.arcTail} />
              </linearGradient>
              <radialGradient id={emberGradId} cx="50%" cy="50%" r="50%">
                <stop offset="0%" stopColor={palette.emberCore} stopOpacity="1" />
                <stop offset="35%" stopColor={palette.emberMid} stopOpacity="0.88" />
                <stop offset="70%" stopColor={palette.emberOuter} stopOpacity="0.42" />
                <stop offset="100%" stopColor={palette.emberOuter} stopOpacity="0" />
              </radialGradient>
            </defs>

            {/* Recessed dark rim channel spanning left-to-right above the life badge */}
            <circle
              cx={SVG_CENTER_X}
              cy={SVG_CENTER_Y}
              r={RING_RADIUS}
              fill="none"
              stroke="rgba(8, 10, 16, 0.56)"
              strokeWidth="4.2"
              strokeLinecap="round"
              strokeDasharray={`${ARC_TRACK_LENGTH} ${RING_CIRCUMFERENCE}`}
              transform={`rotate(${ARC_START_DEG} ${SVG_CENTER_X} ${SVG_CENTER_Y})`}
            />

            {progress > 0.002 && (
              <>
                {/* Soft ambient rim halo */}
                <circle
                  cx={SVG_CENTER_X}
                  cy={SVG_CENTER_Y}
                  r={RING_RADIUS}
                  fill="none"
                  stroke={palette.halo}
                  strokeWidth={frame.urgency === "critical" ? "7.4" : "6.2"}
                  strokeLinecap="round"
                  strokeOpacity={0.36 + pulse * 0.16}
                  strokeDasharray={`${arcLength} ${RING_CIRCUMFERENCE}`}
                  strokeDashoffset={burnedOffset}
                  transform={`rotate(${ARC_START_DEG} ${SVG_CENTER_X} ${SVG_CENTER_Y})`}
                  filter={`url(#${glowFilterId})`}
                />

                {/* Primary luminous fuse arc */}
                <circle
                  cx={SVG_CENTER_X}
                  cy={SVG_CENTER_Y}
                  r={RING_RADIUS}
                  fill="none"
                  stroke={`url(#${arcGradId})`}
                  strokeWidth="3.2"
                  strokeLinecap="round"
                  strokeDasharray={`${arcLength} ${RING_CIRCUMFERENCE}`}
                  strokeDashoffset={burnedOffset}
                  transform={`rotate(${ARC_START_DEG} ${SVG_CENTER_X} ${SVG_CENTER_Y})`}
                />

                {/* Specular champagne highlight along the live fuse */}
                <circle
                  cx={SVG_CENTER_X}
                  cy={SVG_CENTER_Y}
                  r={RING_RADIUS}
                  fill="none"
                  stroke={palette.arcHead}
                  strokeWidth="1.05"
                  strokeOpacity="0.62"
                  strokeLinecap="round"
                  strokeDasharray={`${arcLength} ${RING_CIRCUMFERENCE}`}
                  strokeDashoffset={burnedOffset}
                  transform={`rotate(${ARC_START_DEG} ${SVG_CENTER_X} ${SVG_CENTER_Y})`}
                />
              </>
            )}

            {/* Focused burning ember tip and drifting micro-sparks */}
            {progress > 0.005 && (
              <g>
                <circle
                  cx={tipX}
                  cy={tipY}
                  r={bloomRadius}
                  fill={`url(#${emberGradId})`}
                />
                <circle
                  cx={tipX}
                  cy={tipY}
                  r="3.2"
                  fill={palette.emberMid}
                  opacity="0.92"
                />
                <circle
                  cx={tipX}
                  cy={tipY}
                  r="1.75"
                  fill={palette.emberCore}
                />
                {animate &&
                  SPARK_SEEDS.map((spark, index) => {
                    const life = (nowMs * spark.speed + spark.phase) % 1;
                    const radialDist = 2 + life * spark.spread;
                    const tangentDist = life * spark.tangent;
                    const sx = tipX + cosTip * radialDist + tangentX * tangentDist;
                    const sy = tipY + sinTip * radialDist + tangentY * tangentDist;
                    const opacity = Math.sin(life * Math.PI) * 0.85;
                    return (
                      <circle
                        key={index}
                        cx={sx}
                        cy={sy}
                        r={spark.size * (1 - life * 0.45)}
                        fill={palette.emberCore}
                        opacity={opacity}
                      />
                    );
                  })}
              </g>
            )}
          </svg>
        </motion.span>
      )}
    </AnimatePresence>
  );
}
