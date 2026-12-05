import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type ReactElement,
} from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { useSearchParams } from "react-router-dom";
import {
  ConfirmationDialog,
  Dialog,
  EmptyState,
  toast,
  useAllowsControlMotion,
} from "@spellwake/ui";
import {
  Cards,
  ChevronLeft,
  ChevronRight,
  Dragon,
  Fire,
  Gem,
  Heart,
  Layers,
  Meteor,
  Moon,
  MountainSun,
  ShieldHalved,
  Skull,
  Sparkles,
  Swords,
  Trash2,
  Trophy,
  TrophyStar,
  WandSparkles,
  type IconComponent,
} from "@spellwake/ui/icons";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useAccountSummary } from "../../data/account";
import { BurnUpDissolve } from "../../components/BurnUpDissolve";
import { CountdownPill } from "../../components/CountdownPill";
import { AstrolabeMedallion } from "../../components/medallion/AstrolabeMedallion";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { StageEmpty } from "../../components/StageEmpty";
import {
  dailyMilestoneOffersForAccount,
  MILESTONE_CATALOG,
  totalMilestoneCoins,
  type MilestoneDefinition,
  type MilestoneIconKey,
} from "../../league/milestone-catalog";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { useConnectedOnboarding } from "../../play/connected-onboarding";
import * as s from "./milestones.css";

/* -------------------------------------------------------------------------- */
/* Types & Constants                                                          */
/* -------------------------------------------------------------------------- */

type StepState = "completed" | "active" | "locked";

interface TrackStep {
  readonly id: string;
  readonly index: number;
  readonly objective: string;
  readonly current: number;
  readonly target: number;
  readonly rewardCoins: number;
  readonly state: StepState;
  readonly activeFraction: number;
  readonly icon: IconComponent;
}

interface ActiveTrackView {
  readonly id: string;
  readonly title: string;
  readonly artQuery: string;
  readonly expiresAtMs: number;
  readonly buyInCoins: number;
  readonly steps: readonly TrackStep[];
  readonly activeStepIndex: number;
  readonly pathFraction: number;
}

interface PersistedActiveQuestline {
  readonly defId: string;
  readonly startedAtMs: number;
  readonly expiresAtMs: number;
  readonly activeStepIdx: number;
  readonly activeStepProgress: number;
}

interface PersistedMilestoneState {
  readonly welcomeAbandoned: boolean;
  readonly welcomeExpiresAtMs: number;
  readonly activeQuestlines: readonly PersistedActiveQuestline[];
  readonly consumedByDay: Record<string, string[]>;
}

const MAX_ACTIVE_MILESTONES = 2;
const WELCOME_DURATION_MS = 14 * 24 * 60 * 60 * 1000;
const WELCOME_ART_QUERY = "e:fdn t:planeswalker";
const WELCOME_STEP_ICONS: readonly IconComponent[] = [
  Swords,
  Cards,
  Fire,
  Sparkles,
  TrophyStar,
];

const ICON_MAP: Record<MilestoneIconKey, IconComponent> = {
  sparkles: Sparkles,
  skull: Skull,
  dragon: Dragon,
  gem: Gem,
  wand: WandSparkles,
  cards: Cards,
  moon: Moon,
  meteor: Meteor,
  layers: Layers,
  trophy: Trophy,
  swords: Swords,
  heart: Heart,
  fire: Fire,
  shield: ShieldHalved,
  mountain: MountainSun,
};

function utcDayKey(nowMs: number): string {
  return new Date(nowMs).toISOString().slice(0, 10);
}

function nextUtcMidnightMs(nowMs: number): number {
  const d = new Date(nowMs);
  return Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate() + 1);
}

function storageKeyFor(accountKey: string): string {
  return `spellwake.milestones.v3:${accountKey}`;
}

function loadPersistedState(
  accountKey: string,
  nowMs: number,
): PersistedMilestoneState {
  const fallback: PersistedMilestoneState = {
    welcomeAbandoned: false,
    welcomeExpiresAtMs: nowMs + WELCOME_DURATION_MS,
    activeQuestlines: [],
    consumedByDay: {},
  };
  if (typeof window === "undefined") return fallback;
  try {
    const raw = window.localStorage.getItem(storageKeyFor(accountKey));
    if (!raw) return fallback;
    const parsed = JSON.parse(raw) as Partial<PersistedMilestoneState>;
    const activeQuestlines = Array.isArray(parsed.activeQuestlines)
      ? parsed.activeQuestlines.filter(
          (q) =>
            q &&
            typeof q.defId === "string" &&
            typeof q.expiresAtMs === "number" &&
            q.expiresAtMs > nowMs,
        )
      : [];
    return {
      welcomeAbandoned: Boolean(parsed.welcomeAbandoned),
      welcomeExpiresAtMs:
        typeof parsed.welcomeExpiresAtMs === "number"
          ? parsed.welcomeExpiresAtMs
          : fallback.welcomeExpiresAtMs,
      activeQuestlines,
      consumedByDay: parsed.consumedByDay ?? {},
    };
  } catch {
    return fallback;
  }
}

function savePersistedState(
  accountKey: string,
  value: PersistedMilestoneState,
): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(
      storageKeyFor(accountKey),
      JSON.stringify(value),
    );
  } catch {
    // Ignore storage quota errors.
  }
}

/* -------------------------------------------------------------------------- */
/* Scryfall Art Backdrop Hook                                                 */
/* -------------------------------------------------------------------------- */

function useMilestoneArtUrl(query: string): string | null {
  const { data } = useQuery({
    queryKey: ["milestone-art", query],
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 1000 * 60 * 60,
    retry: false,
    queryFn: async (): Promise<string | null> => {
      try {
        const params = new URLSearchParams({
          q: `${query} -t:basic`,
          order: "edhrec",
          unique: "cards",
        });
        const res = await fetch(
          `https://api.scryfall.com/cards/search?${params.toString()}`,
        );
        if (!res.ok) return null;
        const json = (await res.json()) as {
          data?: Array<{
            image_uris?: { art_crop?: string };
            card_faces?: Array<{ image_uris?: { art_crop?: string } }>;
          }>;
        };
        const first = json.data?.[0];
        return (
          first?.image_uris?.art_crop ??
          first?.card_faces?.[0]?.image_uris?.art_crop ??
          null
        );
      } catch {
        return null;
      }
    },
  });
  return data ?? null;
}

/* -------------------------------------------------------------------------- */
/* Smooth Wave Spline (Medallions Centered Directly on the Curve)             */
/* -------------------------------------------------------------------------- */

interface Point2D {
  readonly x: number;
  readonly y: number;
}

interface CubicSegment {
  readonly p0: Point2D;
  readonly p1: Point2D;
  readonly p2: Point2D;
  readonly p3: Point2D;
}

interface WaveSplineGeometry {
  readonly viewWidth: number;
  readonly viewHeight: number;
  readonly scrollable: boolean;
  readonly nodes: readonly Point2D[];
  readonly segments: readonly CubicSegment[];
  readonly svgPath: string;
  readonly sample: (t: number) => Point2D;
}

function evalCubic(seg: CubicSegment, t: number): Point2D {
  const mt = 1 - t;
  const mt2 = mt * mt;
  const t2 = t * t;
  return {
    x:
      mt2 * mt * seg.p0.x +
      3 * mt2 * t * seg.p1.x +
      3 * mt * t2 * seg.p2.x +
      t2 * t * seg.p3.x,
    y:
      mt2 * mt * seg.p0.y +
      3 * mt2 * t * seg.p1.y +
      3 * mt * t2 * seg.p2.y +
      t2 * t * seg.p3.y,
  };
}

/**
 * Generates a C1-smooth Catmull-Rom spline passing directly through every
 * circular astrolabe medallion center `(x_i, y_i)`. Supports 4 to 15+ steps.
 */
function buildWaveSpline(stepCount: number): WaveSplineGeometry {
  const viewHeight = 268;
  const padX = 110;
  const stepSpacing = 216;
  const viewWidth = Math.max(
    960,
    padX * 2 + Math.max(0, stepCount - 1) * stepSpacing,
  );
  const scrollable = stepCount > 5;

  const midY = 128;
  const amp = 26;

  const nodes: Point2D[] = [];
  for (let i = 0; i < stepCount; i++) {
    const frac = stepCount <= 1 ? 0.5 : i / (stepCount - 1);
    const x = padX + (viewWidth - padX * 2) * frac;
    const y = midY + Math.sin(i * 1.18 + 0.35) * amp;
    nodes.push({ x, y });
  }

  const segments: CubicSegment[] = [];
  let svgPath = "";
  if (nodes.length > 0) {
    svgPath = `M ${nodes[0]!.x.toFixed(1)} ${nodes[0]!.y.toFixed(1)}`;
    for (let i = 0; i < nodes.length - 1; i++) {
      const pPrev = nodes[Math.max(0, i - 1)]!;
      const pCurr = nodes[i]!;
      const pNext = nodes[i + 1]!;
      const pNext2 = nodes[Math.min(nodes.length - 1, i + 2)]!;

      const cp1: Point2D = {
        x: pCurr.x + (pNext.x - pPrev.x) / 6,
        y: pCurr.y + (pNext.y - pPrev.y) / 6,
      };
      const cp2: Point2D = {
        x: pNext.x - (pNext2.x - pCurr.x) / 6,
        y: pNext.y - (pNext2.y - pCurr.y) / 6,
      };
      segments.push({ p0: pCurr, p1: cp1, p2: cp2, p3: pNext });
      svgPath += ` C ${cp1.x.toFixed(1)} ${cp1.y.toFixed(1)}, ${cp2.x.toFixed(1)} ${cp2.y.toFixed(1)}, ${pNext.x.toFixed(1)} ${pNext.y.toFixed(1)}`;
    }
  }

  const sample = (t: number): Point2D => {
    if (segments.length === 0) return nodes[0] ?? { x: 0, y: midY };
    const clamped = Math.max(0, Math.min(1, t));
    const scaled = clamped * segments.length;
    const segIdx = Math.min(segments.length - 1, Math.floor(scaled));
    const localT = scaled - segIdx;
    return evalCubic(segments[segIdx]!, localT);
  };

  return {
    viewWidth,
    viewHeight,
    scrollable,
    nodes,
    segments,
    svgPath,
    sample,
  };
}

interface StardustMote {
  t: number;
  spreadX: number;
  spreadY: number;
  radius: number;
  phase: number;
  speed: number;
  alpha: number;
}

function CelestialParticles({
  spline,
  pathFraction,
}: {
  spline: WaveSplineGeometry;
  pathFraction: number;
}): ReactElement {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const reducedMotion =
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;

    const maxT = Math.max(0.08, Math.min(1, pathFraction + 0.06));
    const moteCount = Math.min(90, Math.max(40, spline.nodes.length * 8));
    const motes: StardustMote[] = Array.from({ length: moteCount }, (_, i) => {
      const seed = (i * 9301 + 49297) % 233280;
      const r1 = seed / 233280;
      const r2 = ((seed * 7 + 131) % 233280) / 233280;
      const r3 = ((seed * 13 + 719) % 233280) / 233280;
      return {
        t: r1 * maxT,
        spreadX: (r2 - 0.5) * 32,
        spreadY: (r3 - 0.5) * 34,
        radius: 0.75 + r2 * 1.4,
        phase: r3 * Math.PI * 2,
        speed: 0.0007 + r1 * 0.0011,
        alpha: 0.35 + r2 * 0.55,
      };
    });

    let rafId = 0;
    const startTime = performance.now();

    const draw = (now: number) => {
      const rect = canvas.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) return;
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const targetW = Math.round(rect.width * dpr);
      const targetH = Math.round(rect.height * dpr);
      if (canvas.width !== targetW || canvas.height !== targetH) {
        canvas.width = targetW;
        canvas.height = targetH;
      }

      ctx.save();
      ctx.scale(dpr, dpr);
      ctx.clearRect(0, 0, rect.width, rect.height);

      const elapsed = now - startTime;
      const scaleX = rect.width / spline.viewWidth;
      const scaleY = rect.height / spline.viewHeight;

      for (const m of motes) {
        const pt = spline.sample(m.t);
        const driftY = reducedMotion
          ? 0
          : Math.sin(elapsed * m.speed + m.phase) * 4.5;
        const driftX = reducedMotion
          ? 0
          : Math.cos(elapsed * m.speed * 0.7 + m.phase) * 3;
        const twinkle = reducedMotion
          ? 0.85
          : 0.45 + 0.55 * Math.sin(elapsed * m.speed * 1.6 + m.phase);

        const x = pt.x * scaleX + m.spreadX + driftX;
        const y = pt.y * scaleY + m.spreadY + driftY;
        const a = m.alpha * twinkle;

        const grad = ctx.createRadialGradient(x, y, 0, x, y, m.radius * 3.1);
        grad.addColorStop(0, `rgba(255, 245, 214, ${a})`);
        grad.addColorStop(0.45, `rgba(226, 196, 137, ${a * 0.55})`);
        grad.addColorStop(1, "rgba(226, 196, 137, 0)");

        ctx.fillStyle = grad;
        ctx.beginPath();
        ctx.arc(x, y, m.radius * 3.1, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();

      if (!reducedMotion) {
        rafId = window.requestAnimationFrame(draw);
      }
    };

    draw(startTime);
    return () => {
      if (rafId) window.cancelAnimationFrame(rafId);
    };
  }, [spline, pathFraction]);

  return (
    <canvas
      ref={canvasRef}
      className={s.particleCanvas}
      aria-hidden="true"
    />
  );
}

/* -------------------------------------------------------------------------- */
/* Active Milestone Track Card                                                */
/* -------------------------------------------------------------------------- */

function MilestoneTrackCard({
  track,
  nowMs,
  onRequestAbandon,
}: {
  track: ActiveTrackView;
  nowMs: number;
  onRequestAbandon: () => void;
}): ReactElement {
  const artUrl = useMilestoneArtUrl(track.artQuery);
  const uid = useId().replace(/:/g, "");
  const gradId = `milestone-gold-${uid}`;
  const glowId = `milestone-glow-${uid}`;

  const spline = useMemo(
    () => buildWaveSpline(track.steps.length),
    [track.steps.length],
  );

  // Horizontal scroll, drag-to-pan, and hover/press-to-glide chevrons
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const dragState = useRef<{ startX: number; scrollLeft: number } | null>(null);
  const glideRaf = useRef<number>(0);
  const glideDir = useRef<-1 | 0 | 1>(0);
  const [isOverflowing, setIsOverflowing] = useState(spline.scrollable);
  const [canScrollLeft, setCanScrollLeft] = useState(false);
  const [canScrollRight, setCanScrollRight] = useState(spline.scrollable);

  const updateScrollBounds = () => {
    const el = scrollRef.current;
    if (!el) return;
    const overflows = el.scrollWidth > el.clientWidth + 6;
    setIsOverflowing(overflows);
    setCanScrollLeft(overflows && el.scrollLeft > 8);
    setCanScrollRight(
      overflows && el.scrollLeft + el.clientWidth < el.scrollWidth - 8,
    );
  };

  const stopGlide = () => {
    glideDir.current = 0;
    if (glideRaf.current) {
      window.cancelAnimationFrame(glideRaf.current);
      glideRaf.current = 0;
    }
  };

  const startGlide = (dir: -1 | 1, speedPxPerSec: number) => {
    stopGlide();
    glideDir.current = dir;
    let last = performance.now();
    const tick = (now: number) => {
      const el = scrollRef.current;
      if (!el || glideDir.current === 0) return;
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      const prev = el.scrollLeft;
      el.scrollLeft += glideDir.current * speedPxPerSec * dt;
      updateScrollBounds();
      if (Math.abs(el.scrollLeft - prev) < 0.1) {
        stopGlide();
        return;
      }
      glideRaf.current = window.requestAnimationFrame(tick);
    };
    glideRaf.current = window.requestAnimationFrame(tick);
  };

  useEffect(() => () => stopGlide(), []);

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    const sync = () => {
      const overflows = el.scrollWidth > el.clientWidth + 6;
      if (overflows) {
        const activeNode = spline.nodes[track.activeStepIndex];
        if (activeNode) {
          const targetLeft = Math.max(0, activeNode.x - el.clientWidth * 0.45);
          el.scrollLeft = targetLeft;
        }
      }
      updateScrollBounds();
    };
    sync();
    const ro = new ResizeObserver(updateScrollBounds);
    ro.observe(el);
    return () => ro.disconnect();
  }, [spline, track.activeStepIndex, track.id]);

  const handlePointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!isOverflowing) return;
    if ((e.target as HTMLElement).closest("button")) return;
    const el = scrollRef.current;
    if (!el) return;
    dragState.current = { startX: e.clientX, scrollLeft: el.scrollLeft };
    el.setPointerCapture(e.pointerId);
  };

  const handlePointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!dragState.current || !scrollRef.current) return;
    const dx = e.clientX - dragState.current.startX;
    scrollRef.current.scrollLeft = dragState.current.scrollLeft - dx;
    updateScrollBounds();
  };

  const handlePointerUp = () => {
    dragState.current = null;
  };

  const scrollByStep = (dir: -1 | 1) => {
    const el = scrollRef.current;
    if (!el) return;
    el.scrollBy({ left: dir * 320, behavior: "smooth" });
  };

  const completedCount = track.steps.filter((st) => st.state === "completed").length;
  const isTrackComplete = track.steps.length > 0 && completedCount === track.steps.length;
  const animate = useAllowsControlMotion();

  return (
    <motion.article
      layout={animate ? "position" : false}
      className={s.trackCard}
      aria-label={`${track.title} milestone`}
      initial={false}
      animate={
        isTrackComplete && animate
          ? { opacity: 1, scale: [1, 1.015, 1] }
          : { opacity: 1, scale: 1 }
      }
      exit={
        animate
          ? {
              opacity: 0,
              scale: 0.98,
              y: -8,
              transition: { duration: 0.45, ease: [0.22, 1, 0.36, 1] },
            }
          : { opacity: 0 }
      }
      transition={{ duration: 0.45, ease: [0.22, 1, 0.36, 1] }}
    >
      {artUrl ? (
        <div
          className={s.trackBackdrop}
          style={{ backgroundImage: `url(${artUrl})` }}
          aria-hidden="true"
        />
      ) : null}
      <div className={s.trackVignette} aria-hidden="true" />
      <div className={s.trackGlowAccent} aria-hidden="true" />

      <div className={s.trackHeader}>
        <div className={s.trackTitleStack}>
          <h2 className={s.trackTitle}>{track.title}</h2>
          <span className={s.trackStepCount}>
            {completedCount} / {track.steps.length} steps
          </span>
        </div>

        <div className={s.trackHeaderEnd}>
          <CountdownPill
            label="Expires in"
            targetMs={track.expiresAtMs}
            nowMs={nowMs}
          />
          <button
            type="button"
            className={s.abandonIconButton}
            onClick={onRequestAbandon}
            aria-label={`Abandon ${track.title}`}
            title="Abandon milestone"
          >
            <Trash2 size={15} aria-hidden="true" />
          </button>
        </div>
      </div>

      <div className={s.pathFrame}>
        {isOverflowing && canScrollLeft ? (
          <button
            type="button"
            className={`${s.pathNavButton} ${s.pathNavPrev}`}
            onMouseEnter={() => startGlide(-1, 260)}
            onMouseLeave={stopGlide}
            onPointerDown={() => startGlide(-1, 460)}
            onPointerUp={stopGlide}
            onPointerCancel={stopGlide}
            onClick={() => scrollByStep(-1)}
            aria-label="Scroll earlier steps"
          >
            <ChevronLeft size={16} aria-hidden="true" />
          </button>
        ) : null}
        {isOverflowing && canScrollRight ? (
          <button
            type="button"
            className={`${s.pathNavButton} ${s.pathNavNext}`}
            onMouseEnter={() => startGlide(1, 260)}
            onMouseLeave={stopGlide}
            onPointerDown={() => startGlide(1, 460)}
            onPointerUp={stopGlide}
            onPointerCancel={stopGlide}
            onClick={() => scrollByStep(1)}
            aria-label="Scroll later steps"
          >
            <ChevronRight size={16} aria-hidden="true" />
          </button>
        ) : null}

        <div
          ref={scrollRef}
          className={s.pathScroll}
          data-scrollable={isOverflowing ? "true" : undefined}
          onScroll={updateScrollBounds}
          onPointerDown={handlePointerDown}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerCancel={handlePointerUp}
        >
          <div
            className={s.pathInner}
            style={{
              width: "100%",
              minWidth: `${spline.viewWidth}px`,
            }}
          >
            <svg
              className={s.pathSvg}
              viewBox={`0 0 ${spline.viewWidth} ${spline.viewHeight}`}
              preserveAspectRatio="none"
              aria-hidden="true"
            >
              <defs>
                <linearGradient id={gradId} x1="0%" y1="0%" x2="100%" y2="0%">
                  <stop offset="0%" stopColor="#c79b4b" />
                  <stop offset="50%" stopColor="#fff1c4" />
                  <stop offset="100%" stopColor="#e5be72" />
                </linearGradient>
                <filter
                  id={glowId}
                  x="-10%"
                  y="-40%"
                  width="120%"
                  height="180%"
                >
                  <feGaussianBlur stdDeviation="5.5" result="blur" />
                  <feMerge>
                    <feMergeNode in="blur" />
                    <feMergeNode in="SourceGraphic" />
                  </feMerge>
                </filter>
              </defs>

              <path
                d={spline.svgPath}
                fill="none"
                stroke="rgba(226, 196, 137, 0.17)"
                strokeWidth={2}
                vectorEffect="non-scaling-stroke"
              />

              {track.pathFraction > 0 ? (
                <path
                  d={spline.svgPath}
                  pathLength={1000}
                  fill="none"
                  stroke={`url(#${gradId})`}
                  strokeWidth={8}
                  strokeLinecap="round"
                  strokeDasharray="1000"
                  strokeDashoffset={1000 * (1 - track.pathFraction)}
                  opacity={0.48}
                  filter={`url(#${glowId})`}
                  vectorEffect="non-scaling-stroke"
                />
              ) : null}

              {track.pathFraction > 0 ? (
                <path
                  d={spline.svgPath}
                  pathLength={1000}
                  fill="none"
                  stroke={`url(#${gradId})`}
                  strokeWidth={2.5}
                  strokeLinecap="round"
                  strokeDasharray="1000"
                  strokeDashoffset={1000 * (1 - track.pathFraction)}
                  vectorEffect="non-scaling-stroke"
                />
              ) : null}
            </svg>

            <CelestialParticles
              spline={spline}
              pathFraction={track.pathFraction}
            />

            {track.steps.map((step, idx) => {
              const pt = spline.nodes[idx]!;
              const leftPct = (pt.x / spline.viewWidth) * 100;
              const topPct = (pt.y / spline.viewHeight) * 100;
              const Icon = step.icon;

              return (
                <div
                  key={step.id}
                  className={s.nodeCenterAnchor}
                  style={{ left: `${leftPct}%`, top: `${topPct}%` }}
                >
                  <AstrolabeMedallion
                    crest={<Icon size={18} aria-hidden="true" />}
                    objective={step.objective}
                    progress={step.current}
                    target={step.target}
                    rewardCoins={step.rewardCoins}
                    state={step.state}
                    showHalo={step.state === "active"}
                    animationIndex={idx}
                  />
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </motion.article>
  );
}

/* -------------------------------------------------------------------------- */
/* Daily Offer Card Inside Picker Modal (No Description / No Step Spoilers)   */
/* -------------------------------------------------------------------------- */

function DailyOfferCard({
  offer,
  consumed,
  insufficientCoins,
  starting,
  onStart,
}: {
  offer: MilestoneDefinition;
  consumed: boolean;
  insufficientCoins: boolean;
  starting: boolean;
  onStart: (offer: MilestoneDefinition) => void;
}): ReactElement {
  const artUrl = useMilestoneArtUrl(offer.artQuery);
  const Icon = ICON_MAP[offer.icon];
  const maxCoins = totalMilestoneCoins(offer);

  return (
    <div
      className={s.offerCard}
      data-consumed={consumed ? "true" : undefined}
    >
      {artUrl ? (
        <div
          className={s.offerArtWash}
          style={{ backgroundImage: `url(${artUrl})` }}
          aria-hidden="true"
        />
      ) : null}
      <div className={s.offerArtFade} aria-hidden="true" />

      <div className={s.offerBody}>
        <div className={s.offerTopRow}>
          <div className={s.offerCrest} aria-hidden="true">
            <Icon size={20} />
          </div>
          <span className={s.offerDuration}>{offer.durationDays} days</span>
        </div>

        <h3 className={s.offerTitle}>{offer.title}</h3>

        <div className={s.offerMetaChamber}>
          <div className={s.offerMetaRow}>
            <span>Steps</span>
            <span className={s.offerMetaValue}>{offer.steps.length}</span>
          </div>
          <div className={s.offerMetaRow}>
            <span>Up to</span>
            <span className={s.offerRewardValue}>
              <img
                src={COIN_ICON_SRC}
                alt=""
                className={s.coinIcon}
                aria-hidden="true"
              />
              <span>{maxCoins.toLocaleString()}</span>
            </span>
          </div>
        </div>
      </div>

      <div className={s.offerFooter}>
        <button
          type="button"
          className={s.startButton}
          disabled={consumed || insufficientCoins || starting}
          onClick={() => onStart(offer)}
        >
          {consumed ? (
            <span>Started today</span>
          ) : insufficientCoins ? (
            <span>Not enough coins</span>
          ) : starting ? (
            <span>Starting…</span>
          ) : (
            <>
              <span>Start for</span>
              <img
                src={COIN_ICON_SRC}
                alt=""
                className={s.coinIcon}
                aria-hidden="true"
              />
              <span>{offer.buyInCoins.toLocaleString()}</span>
            </>
          )}
        </button>
      </div>
    </div>
  );
}

/* -------------------------------------------------------------------------- */
/* Helpers to Build Track Views                                               */
/* -------------------------------------------------------------------------- */

function buildQuestlineTrack(
  def: MilestoneDefinition,
  persisted: PersistedActiveQuestline,
): ActiveTrackView {
  const total = def.steps.length;
  const clampedActive = Math.min(total - 1, Math.max(0, persisted.activeStepIdx));
  const steps: TrackStep[] = def.steps.map((spec, idx) => {
    const Icon = idx === total - 1 ? TrophyStar : ICON_MAP[spec.icon];
    if (idx < persisted.activeStepIdx) {
      return {
        id: spec.id,
        index: idx,
        objective: spec.objective,
        current: spec.target,
        target: spec.target,
        rewardCoins: spec.rewardCoins,
        state: "completed",
        activeFraction: 1,
        icon: Icon,
      };
    }
    if (idx === persisted.activeStepIdx) {
      const current = Math.min(
        spec.target,
        Math.max(0, persisted.activeStepProgress),
      );
      const frac = spec.target > 0 ? current / spec.target : 0;
      return {
        id: spec.id,
        index: idx,
        objective: spec.objective,
        current,
        target: spec.target,
        rewardCoins: spec.rewardCoins,
        state: "active",
        activeFraction: frac,
        icon: Icon,
      };
    }
    return {
      id: spec.id,
      index: idx,
      objective: spec.objective,
      current: 0,
      target: spec.target,
      rewardCoins: spec.rewardCoins,
      state: "locked",
      activeFraction: 0,
      icon: Icon,
    };
  });

  const segments = Math.max(1, total - 1);
  const activeStep = steps[clampedActive]!;
  let pathFraction = 1;
  if (persisted.activeStepIdx < total) {
    if (persisted.activeStepIdx === 0) {
      pathFraction = (activeStep.activeFraction * 0.45) / segments;
    } else {
      pathFraction =
        (persisted.activeStepIdx - 1 + 0.35 + activeStep.activeFraction * 0.65) /
        segments;
    }
  }

  return {
    id: def.id,
    title: def.title,
    artQuery: def.artQuery,
    expiresAtMs: persisted.expiresAtMs,
    buyInCoins: def.buyInCoins,
    steps,
    activeStepIndex: clampedActive,
    pathFraction: Math.max(0, Math.min(1, pathFraction)),
  };
}

/* -------------------------------------------------------------------------- */
/* Main Page                                                                  */
/* -------------------------------------------------------------------------- */

/**
 * League · Milestones: 2-slot dynamic multi-step Milestone questlines and
 * per-player daily 3-option Milestone picker.
 */
export function MilestonesPage(): ReactElement {
  const [searchParams] = useSearchParams();
  const isDemo = searchParams.get("preview") === "demo";
  const { state: accountState, services } = useAccount();
  const queries = useQueryClient();
  const summary = useAccountSummary();
  const { state } = useConnectedOnboarding();
  const owner =
    accountState.status === "ready" && accountState.session.accountId
      ? accountState.session
      : null;
  const availableCoinsRaw = Number(summary.data?.wallet.available);
  const availableCoins = Number.isSafeInteger(availableCoinsRaw)
    ? availableCoinsRaw
    : null;
  const [startingOfferId, setStartingOfferId] = useState<string | null>(null);

  const [nowMs, setNowMs] = useState<number>(() => Date.now());
  useEffect(() => {
    const id = window.setInterval(() => setNowMs(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, []);

  const accountKey: string = isDemo
    ? "demo-player"
    : accountState.status === "ready"
      ? (accountState.session.accountId ?? "guest")
      : "guest";

  const [persisted, setPersisted] = useState<PersistedMilestoneState>(() =>
    loadPersistedState(accountKey, Date.now()),
  );

  useEffect(() => {
    setPersisted(loadPersistedState(accountKey, Date.now()));
  }, [accountKey]);

  const [pickerOpen, setPickerOpen] = useState(false);
  const [abandonTarget, setAbandonTarget] = useState<ActiveTrackView | null>(
    null,
  );
  const [burningTrackId, setBurningTrackId] = useState<string | null>(null);
  const animate = useAllowsControlMotion();

  const todayKey = utcDayKey(nowMs);
  const consumedToday = useMemo(
    () => new Set(persisted.consumedByDay[todayKey] ?? []),
    [persisted.consumedByDay, todayKey],
  );

  const activeIds = useMemo(() => {
    const ids = new Set<string>();
    if (!persisted.welcomeAbandoned) ids.add("welcome");
    for (const q of persisted.activeQuestlines) ids.add(q.defId);
    return ids;
  }, [persisted.welcomeAbandoned, persisted.activeQuestlines]);

  const dailyOffers = useMemo(
    () => dailyMilestoneOffersForAccount(accountKey, todayKey, activeIds),
    [accountKey, todayKey, activeIds],
  );

  const availableCount = useMemo(
    () => dailyOffers.filter((o) => !consumedToday.has(o.id)).length,
    [dailyOffers, consumedToday],
  );

  const handleStartMilestone = async (offer: MilestoneDefinition) => {
    if (consumedToday.has(offer.id) || startingOfferId !== null) return;
    if (!isDemo) {
      if (!owner || !services) {
        toast.error("Sign in to start a milestone.");
        return;
      }
      if (availableCoins !== null && offer.buyInCoins > availableCoins) {
        toast.error("Not enough available coins.");
        return;
      }
      setStartingOfferId(offer.id);
      try {
        const bearer = await ownerBearer(services, owner);
        const res = await services.api.startMilestone(bearer, {
          milestoneId: offer.id,
          requestId: crypto.randomUUID(),
        });
        if (res.status !== "success") {
          const msg =
            res.status === "fail" && "coins" in res.data
              ? "Not enough available coins."
              : "Could not start milestone right now.";
          toast.error(msg);
          return;
        }
        await queries.invalidateQueries({ queryKey: ["account-summary"] });
      } catch {
        toast.error("Could not reach Spellwake to start this milestone.");
        return;
      } finally {
        setStartingOfferId(null);
      }
    }
    const now = Date.now();
    const day = utcDayKey(now);
    const nextConsumed = Array.from(
      new Set([...(persisted.consumedByDay[day] ?? []), offer.id]),
    );
    const demoActiveIdx = isDemo ? Math.min(2, offer.steps.length - 1) : 0;
    const demoStepTarget = offer.steps[demoActiveIdx]?.target ?? 1;
    const newQuestline: PersistedActiveQuestline = {
      defId: offer.id,
      startedAtMs: now,
      expiresAtMs: now + offer.durationDays * 24 * 60 * 60 * 1000,
      activeStepIdx: demoActiveIdx,
      activeStepProgress: isDemo
        ? demoStepTarget > 1
          ? Math.max(1, Math.floor(demoStepTarget * 0.6))
          : 0
        : 0,
    };
    const nextState: PersistedMilestoneState = {
      ...persisted,
      activeQuestlines: [...persisted.activeQuestlines, newQuestline],
      consumedByDay: {
        ...persisted.consumedByDay,
        [day]: nextConsumed,
      },
    };
    setPersisted(nextState);
    savePersistedState(accountKey, nextState);
    setPickerOpen(false);
    toast.success(`Started ${offer.title}`);
  };

  const handleConfirmAbandon = () => {
    if (!abandonTarget) return;
    setBurningTrackId(abandonTarget.id);
    setAbandonTarget(null);
  };

  const finishAbandon = (track: ActiveTrackView) => {
    const nextState: PersistedMilestoneState =
      track.id === "welcome"
        ? {
            ...persisted,
            welcomeAbandoned: true,
          }
        : {
            ...persisted,
            activeQuestlines: persisted.activeQuestlines.filter(
              (q) => q.defId !== track.id,
            ),
          };
    setPersisted(nextState);
    savePersistedState(accountKey, nextState);
    setBurningTrackId(null);
  };

  if (!isDemo && (state.status === "idle" || state.status === "loading")) {
    return (
      <section className={s.page} aria-label="Milestones" role="region">
        <StageEmpty>
          <EmblemLoader label="Loading milestones" />
        </StageEmpty>
      </section>
    );
  }

  if (!isDemo && state.status !== "ready") {
    return (
      <section className={s.page} aria-label="Milestones" role="region">
        <StageEmpty>
          <EmptyState title="Milestones unavailable" />
        </StageEmpty>
      </section>
    );
  }

  // Build active tracks (up to 2 slots)
  const activeTracks: ActiveTrackView[] = [];

  if (!persisted.welcomeAbandoned) {
    const welcomeQualifyingGames = isDemo
      ? 7
      : state.status === "ready"
        ? state.data.welcomeMilestones.qualifyingGames
        : 0;
    const welcomeRawSteps = isDemo
      ? [
          { gamesRequired: 1, rewardCoins: 1000, claimed: true },
          { gamesRequired: 3, rewardCoins: 1500, claimed: true },
          { gamesRequired: 6, rewardCoins: 2000, claimed: true },
          { gamesRequired: 10, rewardCoins: 2500, claimed: false },
          { gamesRequired: 15, rewardCoins: 3000, claimed: false },
        ]
      : state.status === "ready"
        ? state.data.welcomeMilestones.steps
        : [];

    let activeIdx = -1;
    const welcomeSteps: TrackStep[] = welcomeRawSteps.map((st, idx) => {
      const done = st.claimed || welcomeQualifyingGames >= st.gamesRequired;
      const objective =
        st.gamesRequired === 1
          ? "Play your first match"
          : `Play ${st.gamesRequired} matches`;
      const Icon = WELCOME_STEP_ICONS[idx] ?? Sparkles;
      if (done) {
        return {
          id: `welcome-${st.gamesRequired}`,
          index: idx,
          objective,
          current: st.gamesRequired,
          target: st.gamesRequired,
          rewardCoins: st.rewardCoins,
          state: "completed",
          activeFraction: 1,
          icon: Icon,
        };
      }
      if (activeIdx === -1) {
        activeIdx = idx;
        const frac = Math.max(
          0,
          Math.min(1, welcomeQualifyingGames / Math.max(1, st.gamesRequired)),
        );
        return {
          id: `welcome-${st.gamesRequired}`,
          index: idx,
          objective,
          current: Math.min(st.gamesRequired, welcomeQualifyingGames),
          target: st.gamesRequired,
          rewardCoins: st.rewardCoins,
          state: "active",
          activeFraction: frac,
          icon: Icon,
        };
      }
      return {
        id: `welcome-${st.gamesRequired}`,
        index: idx,
        objective,
        current: Math.min(st.gamesRequired, welcomeQualifyingGames),
        target: st.gamesRequired,
        rewardCoins: st.rewardCoins,
        state: "locked",
        activeFraction: 0,
        icon: Icon,
      };
    });

    const segments = Math.max(1, welcomeSteps.length - 1);
    const resolvedActiveIdx =
      activeIdx === -1 ? Math.max(0, welcomeSteps.length - 1) : activeIdx;
    let pathFraction = 1;
    if (activeIdx === 0) {
      pathFraction = (welcomeSteps[0]!.activeFraction * 0.45) / segments;
    } else if (activeIdx > 0) {
      const prevTarget = welcomeRawSteps[activeIdx - 1]!.gamesRequired;
      const curTarget = welcomeRawSteps[activeIdx]!.gamesRequired;
      const segProgress = Math.max(
        0,
        Math.min(
          1,
          (welcomeQualifyingGames - prevTarget) /
            Math.max(1, curTarget - prevTarget),
        ),
      );
      pathFraction = (activeIdx - 1 + 0.35 + segProgress * 0.65) / segments;
    }

    activeTracks.push({
      id: "welcome",
      title: "Welcome",
      artQuery: WELCOME_ART_QUERY,
      expiresAtMs: isDemo
        ? nowMs + (11 * 86400 + 14 * 3600 + 22 * 60) * 1000
        : persisted.welcomeExpiresAtMs,
      buyInCoins: 0,
      steps: welcomeSteps,
      activeStepIndex: resolvedActiveIdx,
      pathFraction: Math.max(0, Math.min(1, pathFraction)),
    });
  }

  for (const q of persisted.activeQuestlines) {
    if (activeTracks.length >= MAX_ACTIVE_MILESTONES) break;
    const def = MILESTONE_CATALOG.find((m) => m.id === q.defId);
    if (!def) continue;
    activeTracks.push(buildQuestlineTrack(def, q));
  }

  const hasOpenSlot = activeTracks.length < MAX_ACTIVE_MILESTONES;
  const availableLabel =
    availableCount === 0
      ? "New options tomorrow"
      : availableCount === 1
        ? "1 option available"
        : `${availableCount} options available`;

  return (
    <section className={s.page} aria-label="Milestones" role="region">
      <div className={s.slotsStack}>
        {activeTracks.map((track) => (
          <motion.div
            key={track.id}
            layout={animate ? "position" : false}
            transition={{ duration: 0.36, ease: [0.22, 1, 0.36, 1] }}
            style={{ width: "100%" }}
          >
            <BurnUpDissolve
              burning={burningTrackId === track.id}
              onComplete={() => finishAbandon(track)}
            >
              <MilestoneTrackCard
                track={track}
                nowMs={nowMs}
                onRequestAbandon={() => setAbandonTarget(track)}
              />
            </BurnUpDissolve>
          </motion.div>
        ))}

        <AnimatePresence>
          {hasOpenSlot && burningTrackId === null ? (
            <motion.button
              key={`add-milestone-slot-${activeTracks.length}`}
              type="button"
              className={s.openSlotDashed}
              disabled={availableCount === 0}
              onClick={() => setPickerOpen(true)}
              aria-label={`Add a Milestone (${availableLabel})`}
              initial={
                animate
                  ? { opacity: 0, y: 20, scale: 0.92, filter: "blur(6px)" }
                  : false
              }
              animate={{ opacity: 1, y: 0, scale: 1, filter: "blur(0px)" }}
              exit={
                animate
                  ? {
                      opacity: 0,
                      scale: 0.96,
                      transition: { duration: 0.18, ease: "easeOut" },
                    }
                  : { opacity: 0, transition: { duration: 0 } }
              }
              transition={{
                duration: 0.5,
                delay: 0.06,
                ease: [0.16, 1, 0.3, 1],
              }}
            >
              <span className={s.openSlotTitle}>Add a Milestone</span>
              <span className={s.openSlotSubtitle}>{availableLabel}</span>
              <span className={s.openSlotAction} aria-hidden="true">
                Open
              </span>
            </motion.button>
          ) : null}
        </AnimatePresence>
      </div>

      {/* 3-Option Daily Milestone Picker Modal */}
      <Dialog
        open={pickerOpen}
        title="Add a Milestone"
        onClose={() => setPickerOpen(false)}
        chrome="bare"
        size="wide"
        className={s.pickerDialog}
      >
        <div className={s.pickerShell}>
          <div className={s.pickerHeader}>
            <h2 className={s.pickerTitle}>Add a Milestone</h2>
            <CountdownPill
              label="Refreshes in"
              targetMs={nextUtcMidnightMs(nowMs)}
              nowMs={nowMs}
            />
          </div>

          <div className={s.offersGrid}>
            {dailyOffers.map((offer) => (
              <DailyOfferCard
                key={offer.id}
                offer={offer}
                consumed={consumedToday.has(offer.id)}
                insufficientCoins={
                  !isDemo &&
                  availableCoins !== null &&
                  offer.buyInCoins > availableCoins
                }
                starting={startingOfferId === offer.id}
                onStart={(chosen) => void handleStartMilestone(chosen)}
              />
            ))}
          </div>
        </div>
      </Dialog>

      {/* Unified Abandon Confirmation Modal */}
      <ConfirmationDialog
        open={abandonTarget !== null}
        title={
          abandonTarget
            ? `Abandon ${abandonTarget.title}?`
            : "Abandon milestone?"
        }
        description="Are you sure you want to abandon this milestone? You keep any rewards already earned."
        tone="danger"
        cancelLabel="Cancel"
        confirmLabel="Abandon"
        onCancel={() => setAbandonTarget(null)}
        onConfirm={handleConfirmAbandon}
      />
    </section>
  );
}
