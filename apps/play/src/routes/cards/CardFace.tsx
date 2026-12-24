import { cardTilt } from "./card-tilt";
import { grip, tiltSurface } from "./card-interaction.css";
import {
  Component,
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useRef,
  useState,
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
import {
  revealContentWarningCard,
  useContentWarningBlurred,
} from "./card-preview-policy";
import * as s from "./cards.css";

const FoilCardCanvas = lazy(
  loadWithRetry(() =>
    import("./FoilCardCanvas").then((mod) => ({ default: mod.FoilCardCanvas })),
  ),
);

/** Isolates WebGL foil chunk/render failures and resets automatically on card/finish changes. */
class FoilCanvasErrorBoundary extends Component<
  { children: ReactNode; resetKey: string; onError?: () => void },
  { failed: boolean; prevResetKey: string }
> {
  override state = { failed: false, prevResetKey: this.props.resetKey };
  static getDerivedStateFromProps(
    nextProps: { resetKey: string },
    prevState: { failed: boolean; prevResetKey: string },
  ) {
    if (nextProps.resetKey !== prevState.prevResetKey) {
      return { failed: false, prevResetKey: nextProps.resetKey };
    }
    return null;
  }
  static getDerivedStateFromError(): { failed: boolean } {
    return { failed: true };
  }
  override componentDidCatch(): void {
    this.props.onError?.();
  }
  override render(): ReactNode {
    return this.state.failed ? null : this.props.children;
  }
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

function initialArtState(url: string | null): ArtState {
  if (!url) return "none";
  return isImageUrlDecoded(url) ? "loaded" : "loading";
}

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
  // Key load state by `url` synchronously during render so URL changes never
  // commit a stale `state` or `stageReady` from the previous card face.
  const [loadState, setLoadState] = useState<{
    url: string | null;
    attempt: number;
    state: ArtState;
    stageReady: boolean;
  }>(() => ({
    url,
    attempt: 0,
    state: initialArtState(url),
    stageReady: false,
  }));
  const urlMatches = loadState.url === url;
  const attempt = urlMatches ? loadState.attempt : 0;
  const state: ArtState = urlMatches ? loadState.state : initialArtState(url);
  const stageReady = urlMatches ? loadState.stageReady : false;
  if (!urlMatches) {
    setLoadState({
      url,
      attempt: 0,
      state: initialArtState(url),
      stageReady: false,
    });
  }

  const [isHovered, setIsHovered] = useState(false);
  const [hoverContainer, setHoverContainer] = useState<HTMLElement | null>(null);
  const [stillUrl, setStillUrl] = useState<string | null>(null);
  const faceRef = useRef<HTMLSpanElement>(null);
  const imgRef = useRef<HTMLImageElement>(null);
  const retryTimerRef = useRef<number | null>(null);
  const treatment = parseCardTreatment(finish, promoTypes, serialNumber);
  const foilId = treatment.finish;
  const originalFrame =
    treatment.originalFrame ??
    originalFoilFrame(foilId, setCode, layout, collectorNumber);
  const resolvedNeon = neonColor ?? treatment.neonColor;
  const resolvedPattern = patternKind ?? treatment.patternKind;
  const isFoil = foilId !== "nonfoil";
  const isContentWarningBlurred = useContentWarningBlurred(
    name,
    contentWarning,
  );
  const handleRevealContentWarning = (
    event: MouseEvent<HTMLSpanElement> | KeyboardEvent<HTMLSpanElement>,
  ) => {
    event.stopPropagation();
    event.preventDefault();
    revealContentWarningCard(name);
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
  const effectiveStageReady = mountLiveStage && stageReady;

  const setStageReadyForUrl = useCallback(
    (ready: boolean) => {
      setLoadState((current) =>
        current.url === url && current.stageReady !== ready
          ? { ...current, stageReady: ready }
          : current,
      );
    },
    [url],
  );

  useEffect(() => {
    if (!mountLiveStage) {
      setStageReadyForUrl(false);
    }
  }, [mountLiveStage, setStageReadyForUrl]);

  useEffect(() => {
    const el = faceRef.current;
    if (!el) return;
    if (!wantsCssTilt) {
      el.style.transform = "";
      el.style.transition = "";
    }
  }, [wantsCssTilt, url]);

  useEffect(() => {
    return () => {
      if (retryTimerRef.current !== null) {
        window.clearTimeout(retryTimerRef.current);
        retryTimerRef.current = null;
      }
    };
  }, [url]);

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
    if (state === "loading" && img && img.complete && img.naturalWidth > 0) {
      rememberImageUrlDecoded(url);
      setLoadState((current) =>
        current.url === url ? { ...current, state: "loaded" } : current,
      );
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
      setHoverContainer(wantsInteractiveStage ? faceRef.current : null);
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
      setStageReadyForUrl(false);
    };
    container.addEventListener("pointerenter", onEnter);
    container.addEventListener("pointerleave", onLeave);
    return () => {
      container.removeEventListener("pointerenter", onEnter);
      container.removeEventListener("pointerleave", onLeave);
    };
  }, [wantsInteractiveStage, isFoil, setStageReadyForUrl]);

  const handleStageReady = useCallback(
    () => setStageReadyForUrl(true),
    [setStageReadyForUrl],
  );
  const handleStageError = useCallback(
    () => setStageReadyForUrl(false),
    [setStageReadyForUrl],
  );

  const face = (
    <span
      ref={faceRef}
      className={wantsInteractiveStage ? `${s.face} ${grip}` : s.face}
      data-card-face=""
      data-foil={foilId}
      data-border={borderColor ?? undefined}
      data-square-corners={squareCorners ? "true" : undefined}
      data-interactive-stage={
        effectiveStageReady && wantsInteractiveStage ? "true" : undefined
      }
      data-foil-stage-active={effectiveStageReady ? "true" : undefined}
      style={wantsCssTilt ? { pointerEvents: "none" } : undefined}
    >
      {source && state !== "failed" && (
        <img
          ref={imgRef}
          className={
            isContentWarningBlurred
              ? `${s.faceImage} ${s.faceImageBlurred}`
              : s.faceImage
          }
          style={effectiveStageReady ? { opacity: 0 } : undefined}
          src={source}
          alt={name}
          crossOrigin={isLocalBlobOrData ? undefined : "anonymous"}
          loading={loading}
          decoding="async"
          draggable={false}
          onLoad={() => {
            rememberImageUrlDecoded(url);
            setLoadState((current) =>
              current.url === url ? { ...current, state: "loaded" } : current,
            );
          }}
          onError={() => {
            setStageReadyForUrl(false);
            if (!isLocalBlobOrData && attempt + 1 < ART_ATTEMPTS) {
              if (retryTimerRef.current !== null) {
                window.clearTimeout(retryTimerRef.current);
              }
              retryTimerRef.current = window.setTimeout(() => {
                retryTimerRef.current = null;
                setLoadState((current) =>
                  current.url === url
                    ? { ...current, attempt: current.attempt + 1 }
                    : current,
                );
              }, 400);
            } else {
              setLoadState((current) =>
                current.url === url
                  ? { ...current, state: "failed", stageReady: false }
                  : current,
              );
            }
          }}
        />
      )}
      {activeStill && state !== "failed" && !effectiveStageReady && (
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
        <FoilCanvasErrorBoundary
          resetKey={`${source}|${foilId}|${resolvedNeon ?? ""}|${resolvedPattern ?? ""}`}
          onError={handleStageError}
        >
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
              tiltMode={wantsInteractiveStage ? "inspect" : "browse"}
              pointerTarget={hoverContainer}
              onReady={handleStageReady}
              onError={handleStageError}
            />
          </Suspense>
        </FoilCanvasErrorBoundary>
      )}
      {source &&
        resolvedSerial &&
        state === "loaded" &&
        !wantsInteractiveStage &&
        !activeStill && (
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
          style={{ pointerEvents: "none" }}
        >
          <span className={s.contentWarningText}>
            Removed by Wizards for culturally offensive art.
          </span>
          <span
            role="button"
            tabIndex={0}
            className={s.contentWarningButton}
            style={{ pointerEvents: "auto" }}
            aria-label={`Show artwork for ${name}`}
            onPointerDown={stopContentWarningPointer}
            onClick={handleRevealContentWarning}
            onKeyDown={handleContentWarningKeyDown}
          >
            Show
          </span>
        </span>
      )}
    </span>
  );
  if (!wantsCssTilt) return face;
  return (
    <span
      className={`${tiltSurface} ${grip}`}
      data-card-tilt=""
      {...cardTilt(faceRef, 1.02, { mode: "inspect" })}
    >
      {face}
    </span>
  );
}
