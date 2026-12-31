import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type ReactElement,
} from "react";
import { useQuery } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import {
  ConfirmationDialog,
  Dialog,
  EmptyState,
  toast,
  useAllowsControlMotion,
} from "@spellwake/ui";
import {
  Ankh,
  Ban,
  Bolt,
  BoltLightning,
  Bomb,
  BookSkull,
  BookSparkles,
  BoxOpen,
  Burst,
  Cards,
  CardsBlank,
  ChevronLeft,
  ChevronRight,
  ClawMarks,
  Crown,
  CrystalBall,
  Cubes,
  DiceD20,
  Dove,
  Dragon,
  Droplet,
  Explosion,
  Eye,
  Fire,
  FireFlameCurved,
  FlagCheckered,
  Gear,
  Gears,
  Gem,
  Ghost,
  Globe,
  Hammer,
  HammerWar,
  HandSparkles,
  HatWizard,
  Heart,
  HeartCrack,
  HeartPulse,
  Hourglass,
  HourglassHalf,
  Layers,
  Medal,
  Meteor,
  Moon,
  Mountain,
  MountainSun,
  Paw,
  Ring,
  Scroll,
  Seedling,
  Shield,
  ShieldHalved,
  Skull,
  SkullCrossbones,
  Sparkles,
  Staff,
  Star,
  Sun,
  Sword,
  Swords,
  Tombstone,
  Tornado,
  Trash2,
  Tree,
  Trees,
  Trophy,
  TrophyStar,
  WandMagicSparkles,
  WandSparkles,
  Wind,
  type IconComponent,
} from "@spellwake/ui/icons";
import { useAccountSummary } from "../../data/account";
import type {
  LeagueActiveMilestone,
  LeagueMilestoneDailyOffer,
} from "../../data/application-api";
import { BurnUpDissolve } from "../../components/BurnUpDissolve";
import { CountdownPill } from "../../components/CountdownPill";
import { AstrolabeMedallion } from "../../components/medallion/AstrolabeMedallion";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { StageEmpty } from "../../components/StageEmpty";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { useConnectedMilestones } from "../../play/connected-milestones";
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

const MAX_ACTIVE_MILESTONES = 2;

const ICON_MAP: Record<string, IconComponent> = {
  anchor: Shield,
  ankh: Ankh,
  ban: Ban,
  biohazard: SkullCrossbones,
  bolt: Bolt,
  "bolt-lightning": BoltLightning,
  bomb: Bomb,
  book: BookSparkles,
  "book-skull": BookSkull,
  "book-sparkles": BookSparkles,
  "box-open": BoxOpen,
  brain: CrystalBall,
  burst: Burst,
  cards: Cards,
  "cards-blank": CardsBlank,
  castle: ShieldHalved,
  "claw-marks": ClawMarks,
  clock: HourglassHalf,
  cog: Gear,
  compass: Globe,
  crown: Crown,
  "crystal-ball": CrystalBall,
  cubes: Cubes,
  "dice-d20": DiceD20,
  dove: Dove,
  dragon: Dragon,
  droplet: Droplet,
  explosion: Explosion,
  eye: Eye,
  feather: Dove,
  fire: Fire,
  "fire-flame-curved": FireFlameCurved,
  "flag-checkered": FlagCheckered,
  flame: FireFlameCurved,
  gear: Gear,
  gears: Gears,
  gem: Gem,
  ghost: Ghost,
  hammer: Hammer,
  "hammer-war": HammerWar,
  "hand-sparkles": HandSparkles,
  "hat-wizard": HatWizard,
  heart: Heart,
  "heart-crack": HeartCrack,
  "heart-pulse": HeartPulse,
  hourglass: Hourglass,
  "hourglass-half": HourglassHalf,
  layers: Layers,
  "layer-group": Layers,
  mask: Ghost,
  "masks-theater": Ghost,
  medal: Medal,
  meteor: Meteor,
  moon: Moon,
  mountain: Mountain,
  "mountain-sun": MountainSun,
  paw: Paw,
  ring: Ring,
  scroll: Scroll,
  seedling: Seedling,
  shield: Shield,
  "shield-halved": ShieldHalved,
  skull: Skull,
  "skull-crossbones": SkullCrossbones,
  sparkles: Sparkles,
  staff: Staff,
  star: Star,
  sun: Sun,
  sword: Sword,
  swords: Swords,
  tombstone: Tombstone,
  tornado: Tornado,
  "tower-observation": Eye,
  tree: Tree,
  trees: Trees,
  trophy: Trophy,
  "trophy-star": TrophyStar,
  wand: WandSparkles,
  "wand-sparkles": WandSparkles,
  "wand-magic-sparkles": WandMagicSparkles,
  water: Droplet,
  wind: Wind,
};

function resolveMilestoneIcon(iconKey: string): IconComponent {
  return ICON_MAP[iconKey] ?? Sparkles;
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
  const viewHeight = 308;
  const padX = 128;
  const stepSpacing = 248;
  const viewWidth = Math.max(
    1020,
    padX * 2 + Math.max(0, stepCount - 1) * stepSpacing,
  );
  const scrollable = stepCount > 4;

  const midY = 148;
  const amp = 24;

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
  baseX: number;
  baseY: number;
  spreadX: number;
  spreadY: number;
  glowRadius: number;
  phase: number;
  speed: number;
  alpha: number;
}

let cachedStardustSprite: HTMLCanvasElement | null = null;
function getStardustGlowSprite(): HTMLCanvasElement | null {
  if (cachedStardustSprite) return cachedStardustSprite;
  if (typeof document === "undefined") return null;
  const sprite = document.createElement("canvas");
  sprite.width = 64;
  sprite.height = 64;
  const sctx = sprite.getContext("2d");
  if (!sctx) return null;
  const grad = sctx.createRadialGradient(32, 32, 0, 32, 32, 32);
  grad.addColorStop(0, "rgba(255, 245, 214, 1)");
  grad.addColorStop(0.45, "rgba(226, 196, 137, 0.55)");
  grad.addColorStop(1, "rgba(226, 196, 137, 0)");
  sctx.fillStyle = grad;
  sctx.fillRect(0, 0, 64, 64);
  cachedStardustSprite = sprite;
  return sprite;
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
    const sprite = getStardustGlowSprite();
    if (!ctx || !sprite) return;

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
      const pt = spline.sample(r1 * maxT);
      return {
        baseX: pt.x,
        baseY: pt.y,
        spreadX: (r2 - 0.5) * 32,
        spreadY: (r3 - 0.5) * 34,
        glowRadius: (0.75 + r2 * 1.4) * 3.1,
        phase: r3 * Math.PI * 2,
        speed: 0.0007 + r1 * 0.0011,
        alpha: 0.35 + r2 * 0.55,
      };
    });

    let width = canvas.clientWidth;
    let height = canvas.clientHeight;
    let dpr = Math.min(window.devicePixelRatio || 1, 2);
    let isVisible = true;
    let disposed = false;
    let rafId = 0;
    const startTime = performance.now();

    const syncSize = (nextW: number, nextH: number) => {
      width = nextW;
      height = nextH;
      dpr = Math.min(window.devicePixelRatio || 1, 2);
      const targetW = Math.round(width * dpr);
      const targetH = Math.round(height * dpr);
      if (
        targetW > 0 &&
        targetH > 0 &&
        (canvas.width !== targetW || canvas.height !== targetH)
      ) {
        canvas.width = targetW;
        canvas.height = targetH;
      }
    };
    syncSize(width, height);

    const draw = (now: number) => {
      rafId = 0;
      if (disposed || !isVisible || document.hidden) return;
      if (width <= 0 || height <= 0) return;

      ctx.save();
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, width, height);

      const elapsed = now - startTime;
      const scaleX = width / spline.viewWidth;
      const scaleY = height / spline.viewHeight;

      for (const m of motes) {
        const driftY = reducedMotion
          ? 0
          : Math.sin(elapsed * m.speed + m.phase) * 4.5;
        const driftX = reducedMotion
          ? 0
          : Math.cos(elapsed * m.speed * 0.7 + m.phase) * 3;
        const twinkle = reducedMotion
          ? 0.85
          : 0.45 + 0.55 * Math.sin(elapsed * m.speed * 1.6 + m.phase);

        const x = m.baseX * scaleX + m.spreadX + driftX;
        const y = m.baseY * scaleY + m.spreadY + driftY;
        const alpha = Math.max(0, Math.min(1, m.alpha * twinkle));
        if (alpha <= 0.004) continue;
        const r = m.glowRadius;
        ctx.globalAlpha = alpha;
        ctx.drawImage(sprite, x - r, y - r, r * 2, r * 2);
      }
      ctx.restore();

      if (!reducedMotion) {
        rafId = window.requestAnimationFrame(draw);
      }
    };

    const startLoop = () => {
      if (disposed || !isVisible || document.hidden) return;
      if (rafId === 0) {
        rafId = window.requestAnimationFrame(draw);
      }
    };

    const stopLoop = () => {
      if (rafId !== 0) {
        window.cancelAnimationFrame(rafId);
        rafId = 0;
      }
    };

    const ro = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (!entry) return;
      syncSize(entry.contentRect.width, entry.contentRect.height);
      if (reducedMotion) {
        stopLoop();
        draw(performance.now());
      } else {
        startLoop();
      }
    });
    ro.observe(canvas);

    const io =
      typeof IntersectionObserver !== "undefined"
        ? new IntersectionObserver(
            (entries) => {
              const latest = entries[entries.length - 1];
              if (!latest) return;
              const nextVisible = latest.isIntersecting;
              if (nextVisible === isVisible) return;
              isVisible = nextVisible;
              if (isVisible) startLoop();
              else stopLoop();
            },
            { rootMargin: "100px 0px" },
          )
        : null;
    io?.observe(canvas);

    const onVisibility = () => {
      if (document.hidden) stopLoop();
      else startLoop();
    };
    document.addEventListener("visibilitychange", onVisibility);

    draw(startTime);
    return () => {
      disposed = true;
      stopLoop();
      ro.disconnect();
      io?.disconnect();
      document.removeEventListener("visibilitychange", onVisibility);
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
  onRequestAbandon,
}: {
  track: ActiveTrackView;
  onRequestAbandon: () => void;
}): ReactElement {
  const artUrl = useMilestoneArtUrl(track.artQuery);
  const uid = useId().replace(/:/g, "");
  const gradId = `milestone-gold-${uid}`;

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
          />
          <button
            type="button"
            className={s.abandonIconButton}
            onClick={onRequestAbandon}
            aria-label={`Abandon ${track.title}`}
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
            <ChevronLeft size={22} strokeWidth={2.2} aria-hidden="true" />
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
            <ChevronRight size={22} strokeWidth={2.2} aria-hidden="true" />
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
              </defs>

              <path
                d={spline.svgPath}
                fill="none"
                stroke="rgba(226, 196, 137, 0.17)"
                strokeWidth={2}
                vectorEffect="non-scaling-stroke"
              />

              {track.pathFraction > 0 ? (
                <>
                  <path
                    d={spline.svgPath}
                    pathLength={1000}
                    fill="none"
                    stroke={`url(#${gradId})`}
                    strokeWidth={14}
                    strokeLinecap="round"
                    strokeDasharray="1000"
                    strokeDashoffset={1000 * (1 - track.pathFraction)}
                    opacity={0.14}
                    vectorEffect="non-scaling-stroke"
                  />
                  <path
                    d={spline.svgPath}
                    pathLength={1000}
                    fill="none"
                    stroke={`url(#${gradId})`}
                    strokeWidth={7}
                    strokeLinecap="round"
                    strokeDasharray="1000"
                    strokeDashoffset={1000 * (1 - track.pathFraction)}
                    opacity={0.28}
                    vectorEffect="non-scaling-stroke"
                  />
                </>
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
                    size="milestone"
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
  insufficientCoins,
  starting,
  onStart,
}: {
  offer: LeagueMilestoneDailyOffer;
  insufficientCoins: boolean;
  starting: boolean;
  onStart: (offer: LeagueMilestoneDailyOffer) => void;
}): ReactElement {
  const artUrl = useMilestoneArtUrl(offer.artQuery);
  const Icon = resolveMilestoneIcon(offer.iconKey);

  return (
    <div
      className={s.offerCard}
      data-consumed={offer.startedToday ? "true" : undefined}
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
            <span className={s.offerMetaValue}>{offer.stepCount}</span>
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
              <span>{offer.totalRewardCoins.toLocaleString()}</span>
            </span>
          </div>
        </div>
      </div>

      <div className={s.offerFooter}>
        <button
          type="button"
          className={s.startButton}
          disabled={offer.startedToday || insufficientCoins}
          aria-busy={starting || undefined}
          aria-disabled={starting || undefined}
          data-starting={starting ? "true" : undefined}
          onClick={() => onStart(offer)}
        >
          {offer.startedToday ? (
            <span>Started today</span>
          ) : starting ? (
            <span>Starting…</span>
          ) : (
            <>
              <span>Start for {offer.buyInCoins.toLocaleString()}</span>
              <img
                src={COIN_ICON_SRC}
                alt=""
                className={s.coinIcon}
                aria-hidden="true"
              />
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

function toActiveTrackView(milestone: LeagueActiveMilestone): ActiveTrackView {
  const total = milestone.steps.length;
  const clampedActive = Math.min(
    Math.max(0, total - 1),
    Math.max(0, milestone.currentStepIndex),
  );
  const steps: TrackStep[] = milestone.steps.map((st) => {
    const frac =
      st.state === "completed"
        ? 1
        : st.state === "active" && st.target > 0
          ? Math.max(0, Math.min(1, st.current / st.target))
          : 0;
    return {
      id: `${milestone.id}-${st.index}`,
      index: st.index,
      objective: st.objective,
      current: st.current,
      target: st.target,
      rewardCoins: st.rewardCoins,
      state: st.state,
      activeFraction: frac,
      icon: resolveMilestoneIcon(st.iconKey),
    };
  });

  const segments = Math.max(1, total - 1);
  const activeStep = steps[clampedActive];
  let pathFraction = 1;
  if (milestone.currentStepIndex < total && activeStep) {
    if (milestone.currentStepIndex === 0) {
      pathFraction = (activeStep.activeFraction * 0.45) / segments;
    } else {
      pathFraction =
        (milestone.currentStepIndex -
          1 +
          0.35 +
          activeStep.activeFraction * 0.65) /
        segments;
    }
  }

  return {
    id: milestone.id,
    title: milestone.title,
    artQuery: milestone.artQuery,
    expiresAtMs: Date.parse(milestone.expiresAt),
    buyInCoins: milestone.buyInCoins,
    steps,
    activeStepIndex: clampedActive,
    pathFraction: Math.max(0, Math.min(1, pathFraction)),
  };
}

/* -------------------------------------------------------------------------- */
/* Main Page                                                                  */
/* -------------------------------------------------------------------------- */

/**
 * League · Milestones: server-authoritative 2-slot multi-step Milestone
 * questlines and per-player daily 3-option Milestone picker.
 */
export function MilestonesPage(): ReactElement {
  const summary = useAccountSummary();
  const connected = useConnectedMilestones();

  const availableCoinsRaw = Number(summary.data?.wallet.available);
  const availableCoins = Number.isSafeInteger(availableCoinsRaw)
    ? availableCoinsRaw
    : null;

  const [startingOfferId, setStartingOfferId] = useState<string | null>(null);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [abandonTarget, setAbandonTarget] = useState<ActiveTrackView | null>(
    null,
  );
  const [burningTrackId, setBurningTrackId] = useState<string | null>(null);
  const animate = useAllowsControlMotion();

  if (connected.state.status === "idle" || connected.state.status === "loading") {
    return (
      <section className={s.page} aria-label="Milestones" role="region">
        <StageEmpty>
          <EmblemLoader label="Loading milestones" />
        </StageEmpty>
      </section>
    );
  }

  if (connected.state.status !== "ready") {
    return (
      <section className={s.page} aria-label="Milestones" role="region">
        <StageEmpty>
          <EmptyState title="Milestones unavailable" />
        </StageEmpty>
      </section>
    );
  }

  const rawActive = connected.state.data.activeMilestones;
  const dailyOffers = connected.state.data.dailyOffers;
  const resetsAtMs = Date.parse(connected.state.data.resetsAt);

  const weeklyCooldown = connected.state.data.weeklyCooldown ?? null;
  const onWeeklyCooldown = weeklyCooldown?.onCooldown ?? false;
  const weeklyCooldownResetsAtMs = weeklyCooldown?.resetsAt
    ? Date.parse(weeklyCooldown.resetsAt)
    : resetsAtMs;
  const activeTracks: ActiveTrackView[] = rawActive.map(toActiveTrackView);
  const availableCount = dailyOffers.filter((o) => !o.startedToday).length;
  const hasOpenSlot = activeTracks.length < MAX_ACTIVE_MILESTONES;
  const availableLabel =
    availableCount === 0
      ? "New options tomorrow"
      : availableCount === 1
        ? "1 option available"
        : `${availableCount} options available`;

  const handleStartMilestone = async (offer: LeagueMilestoneDailyOffer) => {
    if (onWeeklyCooldown || offer.startedToday || startingOfferId !== null) return;

    if (availableCoins !== null && offer.buyInCoins > availableCoins) {
      toast.error("Insufficient balance.");
      return;
    }

    setStartingOfferId(offer.offerId);
    try {
      await connected.startMilestone(offer.offerId);
      setPickerOpen(false);
      toast.success(`Started ${offer.title}`);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Could not start milestone right now.",
      );
    } finally {
      setStartingOfferId(null);
    }
  };

  const handleConfirmAbandon = () => {
    if (!abandonTarget) return;
    setBurningTrackId(abandonTarget.id);
    setAbandonTarget(null);
  };

  const finishAbandon = async (track: ActiveTrackView) => {
    try {
      await connected.abandonMilestone(track.id);
    } catch (err) {
      toast.error(
        err instanceof Error ? err.message : "Could not abandon milestone right now.",
      );
    } finally {
      setBurningTrackId(null);
    }
  };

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
              onComplete={() => void finishAbandon(track)}
            >
              <MilestoneTrackCard
                track={track}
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
              aria-label={`Add milestone (${availableLabel})`}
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
              <span className={s.openSlotTitle}>Add milestone</span>
              <span className={s.openSlotSubtitle}>{availableLabel}</span>
            </motion.button>
          ) : null}
        </AnimatePresence>
      </div>

      {/* 3-Option Daily Milestone Picker Modal */}
      <Dialog
        open={pickerOpen}
        title="Add milestone"
        onClose={() => setPickerOpen(false)}
        chrome="bare"
        size="wide"
        className={s.pickerDialog}
      >
        <div className={s.pickerShell}>
          <div className={s.pickerHeader}>
            <h2 className={s.pickerTitle}>Add milestone</h2>
            <CountdownPill
              label="Refreshes in"
              targetMs={resetsAtMs}
            />
          </div>

          <div className={s.offersStage}>
            <div
              className={s.offersGrid}
              aria-hidden={onWeeklyCooldown || undefined}
            >
              {dailyOffers.map((offer) => (
                <DailyOfferCard
                  key={offer.offerId}
                  offer={offer}
                  insufficientCoins={
                    availableCoins !== null &&
                    offer.buyInCoins > availableCoins
                  }
                  starting={startingOfferId === offer.offerId}
                  onStart={(chosen) => void handleStartMilestone(chosen)}
                />
              ))}
            </div>

            {onWeeklyCooldown ? (
              <div
                className={s.cooldownOverlay}
                role="status"
                aria-live="polite"
              >
                <div className={s.cooldownOverlayCard}>
                  <h3 className={s.cooldownOverlayTitle}>Milestone Cooldown</h3>
                  <CountdownPill
                    label="Available in"
                    targetMs={weeklyCooldownResetsAtMs}
                  />
                </div>
              </div>
            ) : null}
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
