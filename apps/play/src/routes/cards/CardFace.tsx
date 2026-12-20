import {
  Component,
  lazy,
  Suspense,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type ReactElement,
  type ReactNode,
} from "react";
import { ImageOff } from "@spellwake/ui/icons";
import { CardsIcon } from "@spellwake/ui";
import { loadFoilCardStage } from "@spellwake/booster-pack";
import {
  originalFoilFrame,
  parseCardTreatment,
  type CardBorderColor,
  type NeonInkColor,
  type PatternFoilKind,
} from "../../cosmetics/card-foils";
import {
  isImageUrlDecoded,
  rememberImageUrlDecoded,
} from "../../components/stage";
import { loadWithRetry } from "../route-preload";
import * as s from "./cards.css";

const FoilCardCanvas = lazy(
  loadWithRetry(() =>
    import("./FoilCardCanvas").then((mod) => ({ default: mod.FoilCardCanvas })),
  ),
);

/** Isolates WebGL foil chunk/render failures so cards cleanly fall back to 2D art. */
class FoilCanvasErrorBoundary extends Component<
  { children: ReactNode },
  { failed: boolean }
> {
  override state = { failed: false };
  static getDerivedStateFromError(): { failed: boolean } {
    return { failed: true };
  }
  override render(): ReactNode {
    return this.state.failed ? null : this.props.children;
  }
}

/** Cards flagged with `content_warning: true` by Scryfall, blurred until the viewer explicitly clicks Show. */
const CONTENT_WARNING_CARDS = new Set<string>([
  "invoke prejudice",
  "cleanse",
  "stone-throwing devils",
  "pradesh gypsies",
  "jihad",
  "imprison",
  "crusade",
]);
const revealedContentWarningCards = new Set<string>();
const contentWarningListeners = new Set<() => void>();
let contentWarningVersion = 0;

function normalizeCardName(name: string): string {
  return name.trim().toLowerCase();
}

function subscribeContentWarning(listener: () => void): () => void {
  contentWarningListeners.add(listener);
  return () => {
    contentWarningListeners.delete(listener);
  };
}

function getContentWarningSnapshot(): number {
  return contentWarningVersion;
}

function revealContentWarningCard(normalizedName: string): void {
  if (revealedContentWarningCards.has(normalizedName)) return;
  revealedContentWarningCards.add(normalizedName);
  contentWarningVersion += 1;
  for (const listener of contentWarningListeners) listener();
}

/** Total tries at loading one face, the first included. */
const ART_ATTEMPTS = 3;

/** Synchronous mirror of rendered WebGL2 foil stills so right-hand previews show foil on frame 0. */
const FOIL_STILL_CACHE = new Map<string, string>();
const MAX_FOIL_STILL_CACHE = 120;

function rememberFoilStill(key: string, dataUrl: string): void {
  if (FOIL_STILL_CACHE.has(key)) FOIL_STILL_CACHE.delete(key);
  FOIL_STILL_CACHE.set(key, dataUrl);
  if (FOIL_STILL_CACHE.size > MAX_FOIL_STILL_CACHE) {
    const oldest = FOIL_STILL_CACHE.keys().next().value;
    if (oldest !== undefined) FOIL_STILL_CACHE.delete(oldest);
  }
}

export type ArtState = "none" | "loading" | "loaded" | "failed";

/**
 * A card face at printed proportions. A face that fails to load is tried
 * again, three tries in all. Where there is no artwork, or it never loads, a
 * quiet card-sized frame keeps the card's name. Artwork is never invented.
 */
export function CardFace({
  url,
  name,
  finish,
  setCode,
  layout,
  collectorNumber,
  promoTypes,
  neonColor,
  patternKind,
  serialNumber,
  borderColor,
  squareCorners = false,
  contentWarning = false,
  interactiveFoil = false,
  foilIdleMotion,
  reportStatus = false,
  pending = false,
  onStateChange,
  loading = "lazy",
}: {
  url: string | null;
  name: string;
  /** Optional card finish label covering all 18 WebGL2 foil treatments. */
  finish?: string | null | undefined;
  setCode?: string | null | undefined;
  layout?: string | null | undefined;
  collectorNumber?: string | null | undefined;
  /** Optional Scryfall/MTGJSON promoTypes (neonink*, stepandcompleat, manafoil, serialized, etc.). */
  promoTypes?: readonly string[] | null | undefined;
  /** Optional explicit Neon Ink color override. */
  neonColor?: NeonInkColor | undefined;
  /** Optional explicit Pattern Foil lattice kind override. */
  patternKind?: PatternFoilKind | undefined;
  /** Optional serialized plaque stamp (e.g. "042 / 500"). */
  serialNumber?: string | null | undefined;
  /** Optional card border color ("black", "white", "silver", "gold", "borderless"). */
  borderColor?: CardBorderColor | null | undefined;
  /** Square-corner geometry for Collector's Edition (CED/CEI). */
  squareCorners?: boolean | undefined;
  /** Dynamic Scryfall `content_warning` flag (also matched automatically for the 7 canonical cards). */
  contentWarning?: boolean | undefined;
  /** Mounts the real interactive 3D WebGL2 foil shader (used in CardInspector & Live Opener). */
  interactiveFoil?: boolean;
  /** Controls passive idle animation when `interactiveFoil` is enabled. */
  foilIdleMotion?: "shimmer" | "hover-only";
  /** Suppresses the small corner finish tag when the host renders its own stage badge. */
  hideFinishTag?: boolean;
  /** Says "Loading artwork…" over the frame while the face loads, as the inspector does. */
  reportStatus?: boolean;
  /** True while the host is still resolving/baking `url`, showing a quiet loading shimmer instead of a missing-art placeholder. */
  pending?: boolean;
  onStateChange?: (state: ArtState) => void;
  loading?: "lazy" | "eager";
}): ReactElement {
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<ArtState>(() =>
    !url ? "none" : isImageUrlDecoded(url) ? "loaded" : "loading",
  );
  const [stageReady, setStageReady] = useState(false);
  const [isHovered, setIsHovered] = useState(false);
  const [hoverContainer, setHoverContainer] = useState<HTMLElement | null>(null);
  const [stillUrl, setStillUrl] = useState<string | null>(null);
  const faceRef = useRef<HTMLSpanElement>(null);
  const imgRef = useRef<HTMLImageElement>(null);
  const retryTimerRef = useRef<number | null>(null);
  const treatment = parseCardTreatment(finish, promoTypes, serialNumber);
  const foilId = treatment.finish;
  const originalFrame = treatment.originalFrame ?? originalFoilFrame(foilId, setCode, layout, collectorNumber);
  const resolvedNeon = neonColor ?? treatment.neonColor;
  const resolvedPattern = patternKind ?? treatment.patternKind;
  const isFoil = foilId !== "nonfoil";
  useSyncExternalStore(
    subscribeContentWarning,
    getContentWarningSnapshot,
    getContentWarningSnapshot,
  );
  const normalizedName = normalizeCardName(name);
  const isContentWarningBlurred =
    (contentWarning || CONTENT_WARNING_CARDS.has(normalizedName)) &&
    !revealedContentWarningCards.has(normalizedName);
  const handleRevealContentWarning = (
    event: MouseEvent<HTMLSpanElement> | KeyboardEvent<HTMLSpanElement>,
  ) => {
    event.stopPropagation();
    event.preventDefault();
    revealContentWarningCard(normalizedName);
  };
  const handleContentWarningKeyDown = (event: KeyboardEvent<HTMLSpanElement>) => {
    if (event.key === "Enter" || event.key === " ") {
      handleRevealContentWarning(event);
    }
  };
  const stopContentWarningPointer = (event: PointerEvent<HTMLSpanElement>) => {
    event.stopPropagation();
  };
  const resolvedSerial = treatment.serialNumber ?? serialNumber ?? null;
  const hasSpecialBorder =
    Boolean(borderColor) &&
    borderColor !== "black" &&
    borderColor !== "borderless";
  // Mount the live WebGL2 foil shader for foil finishes, serialized plaques, or
  // special printed borders/corners; plain nonfoil cards use GPU CSS 3D tilt so
  // inspecting cards never stalls for a WebGL shader compile or Sobel CPU bake.
  const needsWebGLStage =
    isFoil || Boolean(resolvedSerial) || hasSpecialBorder || Boolean(squareCorners);
  const wantsInteractiveStage =
    interactiveFoil && needsWebGLStage && !isContentWarningBlurred;
  const wantsCssTilt =
    interactiveFoil && !needsWebGLStage && !isContentWarningBlurred;
  const wantsHoverFoilStage =
    !interactiveFoil && isFoil && isHovered && !isContentWarningBlurred;
  const mountLiveStage = wantsInteractiveStage || wantsHoverFoilStage;

  const stageReadyRef = useRef(false);
  stageReadyRef.current = stageReady;

  useEffect(() => {
    if (!wantsInteractiveStage) {
      setStageReady(false);
    }
  }, [wantsInteractiveStage]);

  useEffect(() => {
    const el = faceRef.current;
    if (!el) return;
    if (!wantsCssTilt) {
      el.style.transform = "";
      el.style.transition = "";
    }
  }, [wantsCssTilt, url]);

  const prevUrlRef = useRef(url);

  useEffect(() => {
    return () => {
      if (retryTimerRef.current !== null) {
        window.clearTimeout(retryTimerRef.current);
        retryTimerRef.current = null;
      }
    };
  }, [url]);

  useEffect(() => {
    const urlChanged = prevUrlRef.current !== url;
    prevUrlRef.current = url;
    if (!urlChanged) {
      if (!wantsInteractiveStage) setStageReady(false);
      return;
    }
    setAttempt(0);
    if (!url) {
      setState("none");
      setStageReady(false);
    } else if (wantsInteractiveStage && stageReadyRef.current) {
      // Keep the live WebGL2 FoilCardCanvas mounted so texture updates swap
      // in-place with zero flash or remount flicker.
      setState("loaded");
    } else if (isImageUrlDecoded(url)) {
      setState("loaded");
      if (!wantsInteractiveStage) setStageReady(false);
    } else {
      setState("loading");
      setStageReady(false);
    }
  }, [url, wantsInteractiveStage]);
  useEffect(() => {
    if (!onStateChange) return;
    const img = imgRef.current;
    if (state !== "loaded" || !img || !img.decode) {
      onStateChange(state);
      return;
    }
    // A URL seen earlier can outlive the browser's decoded image cache.
    // A preview replacing another face needs this specific image ready to paint.
    let active = true;
    const ready = () => {
      if (active && img.naturalWidth > 0) onStateChange("loaded");
    };
    void img.decode().then(ready, ready);
    return () => {
      active = false;
    };
  }, [state, url, attempt, onStateChange]);
  useEffect(() => {
    const img = imgRef.current;
    if (
      state === "loading" &&
      img &&
      img.complete &&
      img.naturalWidth > 0
    ) {
      rememberImageUrlDecoded(url);
      setState("loaded");
    }
  }, [state, url, attempt]);
  const isLocalBlobOrData =
    url !== null && (url.startsWith("blob:") || url.startsWith("data:"));
  const source =
    url && attempt > 0 && !isLocalBlobOrData
      ? `${url}${url.includes("?") ? "&" : "?"}try=${attempt}`
      : url;

  const stillKey =
    source && isFoil
      ? `${source}|${foilId}|${originalFrame ?? ""}|${resolvedNeon ?? ""}|${resolvedPattern ?? ""}|${resolvedSerial ?? ""}|${borderColor ?? ""}|${squareCorners ? "1" : "0"}`
      : null;
  const cachedStill = stillKey ? (FOIL_STILL_CACHE.get(stillKey) ?? null) : null;
  const activeStill =
    stillUrl && stillKey && FOIL_STILL_CACHE.get(stillKey) === stillUrl
      ? stillUrl
      : cachedStill;

  useEffect(() => {
    if (!source || !isFoil || !stillKey) {
      setStillUrl(null);
      return;
    }
    const existing = FOIL_STILL_CACHE.get(stillKey);
    if (existing) {
      setStillUrl(existing);
      return;
    }
    if (state !== "loaded" || wantsInteractiveStage) {
      setStillUrl(null);
      return;
    }
    let cancelled = false;
    void loadFoilCardStage()
      .then((mod) =>
        mod.renderFoilCardStill({
          url: source,
          finish: foilId,
          originalFrame,
          ...(resolvedNeon ? { neonColor: resolvedNeon } : {}),
          ...(resolvedPattern ? { patternKind: resolvedPattern } : {}),
          ...(resolvedSerial ? { serialNumber: resolvedSerial } : {}),
          ...(borderColor ? { borderColor } : {}),
          ...(squareCorners ? { squareCorners } : {}),
        }),
      )
      .then((rendered) => {
        if (rendered) rememberFoilStill(stillKey, rendered);
        if (!cancelled) setStillUrl(rendered);
      })
      .catch(() => {
        if (!cancelled) setStillUrl(null);
      });
    return () => {
      cancelled = true;
    };
  }, [
    source,
    stillKey,
    isFoil,
    state,
    wantsInteractiveStage,
    foilId,
    originalFrame,
    resolvedNeon,
    resolvedPattern,
    resolvedSerial,
    borderColor,
    squareCorners,
  ]);
  useEffect(() => {
    if (wantsInteractiveStage || !isFoil) {
      setHoverContainer(null);
      setIsHovered(false);
      return;
    }
    const face = faceRef.current;
    if (!face) return;
    const container =
      face.closest<HTMLElement>("button, a, [data-card-tile]") ?? face;
    setHoverContainer(container);
    const onEnter = () => setIsHovered(true);
    const onLeave = () => {
      setIsHovered(false);
      setStageReady(false);
    };
    container.addEventListener("pointerenter", onEnter);
    container.addEventListener("pointerleave", onLeave);
    return () => {
      container.removeEventListener("pointerenter", onEnter);
      container.removeEventListener("pointerleave", onLeave);
    };
  }, [wantsInteractiveStage, isFoil]);

  const handleCssTiltMove = wantsCssTilt
    ? (event: PointerEvent<HTMLSpanElement>) => {
        const el = faceRef.current;
        if (!el || (event.pointerType === "touch" && !el.closest("[data-zoom-card]"))) return;
        if (
          typeof window !== "undefined" &&
          window.matchMedia("(prefers-reduced-motion: reduce)").matches
        ) {
          return;
        }
        const rect = el.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) return;
        const nx = Math.max(-1, Math.min(1, ((event.clientX - rect.left) / rect.width) * 2 - 1));
        const ny = Math.max(-1, Math.min(1, ((event.clientY - rect.top) / rect.height) * 2 - 1));
        const rx = (-ny * 10).toFixed(2);
        const ry = (nx * 12).toFixed(2);
        el.style.transition = "transform 70ms ease-out";
        el.style.transform = `perspective(900px) rotateX(${rx}deg) rotateY(${ry}deg) scale3d(1.02,1.02,1.02)`;
      }
    : undefined;
  const handleCssTiltLeave = wantsCssTilt
    ? () => {
        const el = faceRef.current;
        if (!el) return;
        el.style.transition = "transform 240ms cubic-bezier(0.22, 1, 0.36, 1)";
        el.style.transform = "";
      }
    : undefined;

  return (
    <span
      ref={faceRef}
      className={s.face}
      data-card-face=""
      data-foil={foilId}
      data-border={borderColor ?? undefined}
      data-square-corners={squareCorners ? "true" : undefined}
      data-interactive-stage={
        stageReady && wantsInteractiveStage ? "true" : undefined
      }
      onPointerMove={handleCssTiltMove}
      onPointerLeave={handleCssTiltLeave}
    >
      {source && state !== "failed" && (
        <img
          ref={imgRef}
          className={
            isContentWarningBlurred
              ? `${s.faceImage} ${s.faceImageBlurred}`
              : s.faceImage
          }
          style={stageReady && mountLiveStage ? { opacity: 0 } : undefined}
          src={source}
          alt={name}
          crossOrigin={isLocalBlobOrData ? undefined : "anonymous"}
          loading={loading}
          decoding="async"
          draggable={false}
          onLoad={() => {
            rememberImageUrlDecoded(url);
            setState("loaded");
          }}
          onError={() => {
            if (attempt + 1 < ART_ATTEMPTS) {
              if (retryTimerRef.current !== null) {
                window.clearTimeout(retryTimerRef.current);
              }
              retryTimerRef.current = window.setTimeout(() => {
                retryTimerRef.current = null;
                setAttempt((n) => n + 1);
              }, 400);
            } else {
              setState("failed");
            }
          }}
        />
      )}
      {activeStill && !(mountLiveStage && stageReady) && (
        <img
          className={
            isContentWarningBlurred
              ? `${s.foilStillImage} ${s.faceImageBlurred}`
              : s.foilStillImage
          }
          src={activeStill}
          alt=""
          aria-hidden="true"
          draggable={false}
        />
      )}
      {source && state === "loaded" && mountLiveStage && (
        <FoilCanvasErrorBoundary>
          <Suspense fallback={null}>
            <FoilCardCanvas
              url={source}
              finish={foilId}
              originalFrame={originalFrame}
              {...(resolvedNeon ? { neonColor: resolvedNeon } : {})}
              {...(resolvedPattern ? { patternKind: resolvedPattern } : {})}
              {...(resolvedSerial ? { serialNumber: resolvedSerial } : {})}
              {...(borderColor ? { borderColor } : {})}
              {...(squareCorners ? { squareCorners } : {})}
              {...(foilIdleMotion ? { idleMotion: foilIdleMotion } : {})}
              {...(wantsHoverFoilStage ? { pointerTarget: hoverContainer } : {})}
              onReady={() => setStageReady(true)}
            />
          </Suspense>
        </FoilCanvasErrorBoundary>
      )}
      {source &&
        resolvedSerial &&
        state === "loaded" &&
        !wantsInteractiveStage &&
        !stillUrl && (
          <span className={s.serialBadge} aria-hidden="true">
            {resolvedSerial}
          </span>
        )}
      {((pending && !source) || (Boolean(source) && state === "loading")) &&
        state !== "failed" && (
          <span
            className={s.pendingSurface}
            role="img"
            aria-label={`Loading ${name}`}
          >
            <span className={s.pendingTitleBar} aria-hidden="true" />
            <span className={s.pendingArt} aria-hidden="true" />
            <span className={s.pendingTypeBar} aria-hidden="true" />
            <span className={s.pendingRules} aria-hidden="true">
              <span className={s.pendingLine} style={{ width: "86%" }} />
              <span className={s.pendingLine} style={{ width: "72%" }} />
              <span className={s.pendingLine} style={{ width: "54%" }} />
            </span>
          </span>
        )}
      {(state === "failed" || (!pending && state === "none")) && (
        <span className={s.placeholder} role="img" aria-label={name}>
          {state === "failed" ? (
            <ImageOff className={s.placeholderIcon} aria-hidden="true" />
          ) : (
            <CardsIcon className={s.placeholderIcon} aria-hidden="true" />
          )}
          <span className={s.placeholderName}>{name}</span>
        </span>
      )}
      {reportStatus && state === "loading" && (
        <span className={s.artStatus} role="status">
          <span className={s.smallSpinner} aria-hidden="true" />
          Loading artwork…
        </span>
      )}
      {isContentWarningBlurred && source && state !== "failed" && (
        <span
          className={s.contentWarningOverlay}
          onPointerDown={stopContentWarningPointer}
          onClick={(event) => {
            event.stopPropagation();
            event.preventDefault();
          }}
        >
          <span className={s.contentWarningText}>
            Removed by Wizards for culturally offensive art.
          </span>
          <span
            role="button"
            tabIndex={0}
            className={s.contentWarningButton}
            aria-label={`Show artwork for ${name}`}
            onClick={handleRevealContentWarning}
            onKeyDown={handleContentWarningKeyDown}
          >
            Show
          </span>
        </span>
      )}
    </span>
  );
}
